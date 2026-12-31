# Native desktop video

This Rust library adapts Bluefin Native Remote's view-only H.264 stream to
an application-owned Linux or Windows renderer. It is separate from the
packaged desktop preview. It has no entry point for pairing, network
addresses, credentials, capture, audio, or input.

## Integration

The application owns a fresh `Call`, the current personal passkey-backed
`Owner`, a reviewed Connect peer route and the approved relay policy.
Revalidate the link before starting. On revocation, window close, account
change or selection change, call `call.revoke()` immediately, remove the
texture and discard all pending UI updates from that attempt. Use a fresh
call, proof and surface for a subsequent attempt.

Create the window's handoff with `let (display, surface) = latest(wake_ui);`.
Keep `display` on the UI thread and move `surface` to the call worker.
`wake_ui` schedules a repaint from the worker and must return promptly.
Use the existing application state on that worker.

```rust,ignore
use bluefin_desktop_native::renderer;

call.view(&owner, reviewed_route, approved_relays, ready, renderer(&call, surface)).await
```

This uses `Call::view` with optional services disabled. Connect controls the
handshake, signed grant, ordering and receipts. Keep synchronous decoding
off the UI thread. Do not block the worker waiting for a repaint.

On each wake, use `display.take()`. For `Update::Frame(picture)`, the luma,
Cb and Cr planes in `picture.frame` have strides of width, half width and
half width. Upload them as I420 using `picture.format` for colour metadata.
`picture.pts_us` is the sender's monotonic time. Discard the texture on
`Update::Closed` and leave it untouched for `Update::Unchanged`. Never reuse
the display across calls. The worker keeps at most one unclaimed decoded
picture. Slow repaints replace it without dropping any compressed deltas.
A receipt means successful decode and handoff. It does not prove scan-out.
Implement `Surface` directly for synchronous upload and explicit refusal.

## Bounds and lifecycle

The software decoder supports progressive 8-bit 4:2:0 I/P video, up to
4096 on either coded axis and 4096 × 2304 coded pixels, four reference
frames and 16 slices per picture. Packets use the native 2 MiB limit,
four-byte AVCC lengths and separate SPS and PPS on every IDR. Each IDR
starts a fresh reference chain. Finalizing each complete packet immediately
avoids waiting for the next picture or filling a reordering queue. The
decoder checks for revocation before decode, before handoff and after
handoff. It cannot interrupt work inside a synchronous codec or surface call.
Failure closes the consumer. Dropping the callback clears the surface even
on future cancellation. Surface callbacks must not panic.

The pinned software codec's internal header parsers are used to check
geometry, parameter set references and slice ordering before decode.
Recheck those contracts on dependency updates. The codec can conceal
bitstream errors. No hardware acceleration or frame-rate guarantee is
provided. Window creation, rendering and passkey UI belong to the app.

## Offline verification

From this directory, use an external Cargo target directory. The normal
build includes the typed Connect callback and a pre-revoked call test.
The media-only build needs no Connect runtime.

```sh
cargo test -j1 --locked --lib
cargo test -j1 --locked --no-default-features --lib
cargo check -j1 --locked --no-default-features --all-targets --target x86_64-pc-windows-gnu --target aarch64-pc-windows-gnullvm
```

For a byte comparison use a fresh private directory in `QA` and FFmpeg
with libx264. The ignored test reads 64 generated single-slice Annex B
pictures and checks every decoded plane against FFmpeg. Its wall-clock
timings cover packet processing through entry to the sink. File reading,
reference comparison, networking and display are outside that interval.

```sh
umask 077
export GENERATED_H264="${QA:?}/generated.h264" REFERENCE_I420="$QA/reference.i420"
ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=640x360:rate=60 -frames:v 64 \
  -pix_fmt yuv420p -c:v libx264 -threads 1 -tune zerolatency \
  -x264-params keyint=30:scenecut=0:ref=1 -f h264 "$GENERATED_H264"
ffmpeg -nostdin -v error -threads 1 -i "$GENERATED_H264" -an -pix_fmt yuv420p \
  -vframes 64 -c:v rawvideo -threads 1 -f rawvideo "$REFERENCE_I420"
cargo test -j1 --locked --no-default-features --lib generated_stream -- --ignored --nocapture
```
