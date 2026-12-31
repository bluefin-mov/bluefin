# Bluefin Remote macOS H.264 encoder

The native Remote feature consumes this encoder on macOS and Mac Catalyst.
The standalone benchmark still uses generated images exclusively. A passing
benchmark covers encoding only. See the [native integration and qualification
notes](../../native-remote/README.md) for the separate Connect and display path.

This crate has no screen discovery, permission requests, desktop input,
socket or authentication path. Its benchmark accepts only generated images.

## Host interface

1. The host must authenticate the selected peer, obtain the user's explicit
   system selection and honor screen recording permission. Keep keyboard and
   mouse authorization separate. Use a ScreenCaptureKit stream for the
   selected content with video-range NV12 (`420v`) and even pixel dimensions.
2. On a serial encoding worker create
   `Encoder::interactive(width, height, fps, bitrate_bps)?` with four `u32` values.
   VideoToolbox must supply a hardware H.264 encoder. The library checks
   the active encoder ID against the system's hardware encoder list and
   enables real-time operation with frame reordering disabled.
3. Attach an ordered output handler with `encoder.with_delivery(handler)?`.
   The handler may run inline or on a VideoToolbox thread. It must return
   promptly, avoid reentry and return false on failure. Only submit complete
   samples with `unsafe { encoder.try_submit(pixel_buffer, pts_us, force_keyframe) }?`.
   Pass a borrowed `CVPixelBufferRef`, an increasing microsecond timestamp
   and a keyframe request. VideoToolbox retains the immutable surface as needed.
   The encoder does not map its planes on the CPU. The blocking `encode` API
   remains available on encoders without a handler.
4. Count `pending()?` against viewer credits before submitting. The encoder
   admits at most two pictures, including any waiting for an earlier callback.
   A false submission result skips only a raw sample. Native peers negotiate
   AVC separately. Convert each complete access unit with `into_native_packet()`
   for the length-prefixed wire format. A keyframe contains SPS, PPS and IDR.
   The native path writes length prefixes and the ten-byte header while
   unpacking. Only the benchmark converts to Annex B. A picture that exceeds
   the wire bound is withheld with its dependent deltas. The next submission
   requests an IDR. Delivery can resume only at an in-budget keyframe.
   Malformed data or a rejected submission still terminates delivery.
   The generated loop reports discarded encoded pictures separately. Its
   default mode fails on any loss. The explicit `exercise-recovery` option
   still checks exact accounting and invalid frames but permits a measured
   discard. A recovery result is insufficient for lossless acceptance.
5. Call `drain()?` when input goes idle or a measured sequence ends. On
   withdrawal of consent, selection or peer authorization, revoke delivery
   immediately before tearing down the encoder. Recreate it for a new size
   or format. Fail closed on incompatible frames.

## Reproduce with synthetic images

On a Mac with Rust 2024 edition support and the macOS SDK, run these from
this directory. There are no third-party Rust dependencies.

```sh
cargo test --locked --offline
cargo run --locked --offline --release --features bench --bin mac-encode-bench -- 1920 1080 60 12000000 360
cargo run --locked --offline --release --features bench --bin mac-encode-bench -- 3840 2160 60 32000000 360
```

Compare the same interactive encoder settings with one blocking frame
(`--interactive`) and a two-frame window (`--async`). Prefix either mode
with `--paced` to schedule the measured frames at the given rate. The
paced benchmark uses an active wait on one CPU thread to avoid macOS timer
coalescing. It keeps every input and counts submissions that start at least
one frame interval late in `late_inputs`. The application uses no busy wait.
Without a mode flag it retains the original blocking hardware configuration.

```sh
for mode in --interactive --async; do
    cargo run --locked --offline --release --features bench --bin mac-encode-bench -- --paced "$mode" 1920 1080 120 12000000 1200
done
```

The arguments are pixel width, height, expected frame rate, target bits per
second and measured frame count. An optional sixth argument writes the
measured stream to a **new** file. Use a separate validation run to exclude
file I/O from throughput measurements.

```sh
cargo run --locked --offline --release --features bench --bin mac-encode-bench -- 1920 1080 60 12000000 180 synthetic.h264
ffprobe -v error -count_frames -show_entries stream=codec_name,profile,width,height,has_b_frames,nb_read_frames synthetic.h264
ffmpeg -v error -xerror -i synthetic.h264 -f null -
```

The benchmark replays 16 immutable IOSurfaces with generated scrolling marks
and a moving block. It warms up for 32 frames, then drives the encoder
without pacing by default, requesting an IDR every two seconds of video time. Latency
runs from submission through hardware completion and Annex B conversion.
The separate `submit_p95_ms` measures time on the submitting thread.
Faster submission can coexist with longer completion times when the
hardware window is full. The first-frame time excludes session creation. Throughput covers the
measured loop, including any optional file writes. These numbers exclude
capture, transport, decoding and presentation. A synthetic loop cannot
establish end-to-end Remote latency or compare quality across codecs.
