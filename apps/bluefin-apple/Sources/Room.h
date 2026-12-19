#pragma once
#include <stdint.h>
#include <stdbool.h>

typedef struct {
    double time, utc, duration, seconds;
    uint32_t width, height, video_w, video_h, kind, flags;
    int32_t offset;
    float yaw, pitch, zoom, light, gain, rate;
} BluefinRoomFrame;

void *bluefin_room_create(void *layer, const char *folder, const char *zone);
bool bluefin_room_draw(void *room, const BluefinRoomFrame *frame, void *texture, const void *owner);
void bluefin_room_destroy(void *room);

#include <stddef.h>
typedef struct { float left, top, width, height, x, y, w, h; } BluefinSeat;
typedef struct { const uint8_t *bytes; size_t len; } BluefinRoomLabel;
BluefinSeat bluefin_room_seat(uint32_t kind, float width, float height, bool enlarged);
BluefinRoomLabel bluefin_room_label(uint32_t kind);
