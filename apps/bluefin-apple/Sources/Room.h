#pragma once
#include <stdint.h>
#include <stdbool.h>

typedef struct { float x, y, z; } BluefinRoomEye;
typedef struct {
    double time, utc, duration, seconds;
    uint32_t width, height, video_w, video_h, kind, flags;
    int32_t offset;
    float yaw, pitch, zoom, light, gain, rate;
    BluefinRoomEye eye;
    uint32_t hue;
    // [RGB mode:1 | dimming:7 | RGB or Kelvin:24]. Zero follows room.
    uint32_t fixtures[30];
    // Presentation ratio after clean aperture and pixel aspect correction.
    // video_w and video_h remain the size of the underlying Metal texture.
    float display_aspect;
} BluefinRoomFrame;

void *bluefin_room_create_with_range(void *layer, const char *folder, const char *zone, bool extended);
bool bluefin_room_busy(void *room, double now_ms);
double bluefin_room_refine_at(const void *room);
void bluefin_room_prepare_den(void *room);
bool bluefin_room_draw(void *room, const BluefinRoomFrame *frame, void *texture, const void *owner);
void bluefin_room_destroy(void *room);
void bluefin_room_trim(void);

#include <stddef.h>
typedef struct { float left, top, width, height, x, y, w, h; } BluefinSeat;
typedef struct { const uint8_t *bytes; size_t len; } BluefinRoomLabel;
BluefinSeat bluefin_room_seat(uint32_t kind, float width, float height, bool enlarged);
BluefinRoomLabel bluefin_room_label(uint32_t kind);
BluefinRoomLabel bluefin_room_layout(void);
// 0 controls, 1 switch seats, 2 present the original movie.
uint8_t bluefin_room_tap(const void *player, float u, float v);
BluefinRoomEye bluefin_room_step(uint32_t kind, BluefinRoomEye eye, float yaw, float forward, bool reset);
