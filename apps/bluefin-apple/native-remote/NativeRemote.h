#ifndef BLUEFIN_NATIVE_REMOTE_H
#define BLUEFIN_NATIVE_REMOTE_H
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
typedef struct BFCall BFCall;
typedef struct BFEncoder BFEncoder;
/* All callback data is borrowed for that invocation. Retain the call and
   callback context through the blocking run. Stop may be called concurrently.
   Free once, after network and capture queues are both done. */
BFCall *bf_native_call(void);
void bf_native_stop(const BFCall *);
void bf_native_free(BFCall *);
typedef void (*BFRoute)(void *,const uint8_t *,size_t);
typedef void (*BFReady)(void *,int32_t,uint64_t);
typedef bool (*BFRender)(void *,int64_t,const uint8_t *,size_t,const uint8_t *,size_t,const uint8_t *,size_t);
/* Two 32-byte secrets followed by the selected peer route and independently
   approved relays as length-delimited JSON. Zero fps selects view-only client. */
bool bf_native_run(const BFCall *,const uint8_t *,const uint8_t *,
                   const uint8_t *,size_t,const uint8_t *,size_t,uint32_t,
                   void *,BFRoute,BFReady,BFRender);
#if __APPLE__
#include <TargetConditionals.h>
#if TARGET_OS_OSX || TARGET_OS_MACCATALYST
/* All encoder operations must use the same serial queue. A positive result
   means submitted, zero means skipped before encoding, negative is terminal. */
BFEncoder *bf_native_encoder(uint32_t,uint32_t,uint32_t,uint32_t);
int32_t bf_native_frame(const BFCall *, BFEncoder *,void *,int64_t,bool);
void bf_native_encoder_free(BFEncoder *);
#endif
#endif
#endif
