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
