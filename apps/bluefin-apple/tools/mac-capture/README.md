# Bluefin Remote macOS H.264 encoder

Experimental hardware path for generated frames. The default build exports no
encoder or executable. The Rust encoder is compiled only for tests or
the opt-in synthetic benchmark. The raw pixel-buffer method is private
even with that feature enabled. This crate is outside the shipping client and
host dependency graphs. A hardware test covers generated frames only. Production use still requires
permission handling, codec negotiation and end-to-end validation.

This crate has no screen discovery, permission requests, desktop input,
socket or authentication path. Its benchmark accepts only generated images.

## Interface for future host integration

1. The host must authenticate the selected peer, obtain the user's explicit
   system selection and honor screen recording permission. Keep keyboard and
   mouse authorization separate. Use a ScreenCaptureKit stream for the
   selected content with video-range NV12 (`420v`) and even pixel dimensions.
2. On a serial encoding worker create
   `Encoder::new(width, height, fps, bitrate_bps)?` with four `u32` values.
   VideoToolbox must supply a hardware H.264 encoder. The library checks
   the active encoder ID against the system's hardware encoder list and
   enables real-time operation with frame reordering disabled.
3. Use only complete samples. Retain the latest pending sample while the
   worker is busy, releasing any superseded sample. For each processed
   sample call `unsafe { encoder.encode(pixel_buffer, pts_us, force_keyframe) }?`
   with the borrowed `CVPixelBufferRef` as `*mut std::ffi::c_void`, an increasing
   `i64` microsecond timestamp and a `bool`. The call waits for the compressed
   sample. Keep the buffer alive through the call and never write to an
   in-use surface. The encoder does not map the input on the CPU.
4. Negotiate H.264 Annex B with the viewer. Send each `AccessUnit` as one
   video frame with its `pts_us`, `keyframe` and `annex_b` bytes. A keyframe
   contains SPS, PPS and IDR. Request one after a decoder reset, peer change
   or dropped encoded frame. An existing VP8 stream requires its own codec
   negotiation. Avoid a growing transmit queue.
5. Stop delivery and discard queued frames when consent, selection or peer
   authorization changes. Tear down the session on errors and recreate it
   for a new size or format. Fail closed on incompatible frames.

## Reproduce with synthetic images

On a Mac with Rust 2024 edition support and the macOS SDK, run these from
this directory. There are no third-party Rust dependencies.

```sh
cargo test --locked --offline
cargo run --locked --offline --release --features bench --bin mac-encode-bench -- 1920 1080 60 12000000 360
cargo run --locked --offline --release --features bench --bin mac-encode-bench -- 3840 2160 60 32000000 360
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
without pacing, requesting an IDR every two seconds of video time. Latency
runs from submission through hardware completion and Annex B conversion.
The first-frame time excludes session creation. Throughput covers the
measured loop, including any optional file writes. These numbers exclude
capture, transport, decoding and presentation. A synthetic loop cannot
establish end-to-end Remote latency or compare quality across codecs.
