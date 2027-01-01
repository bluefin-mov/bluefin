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
