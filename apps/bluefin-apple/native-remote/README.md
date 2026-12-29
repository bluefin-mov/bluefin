# Native Remote video

This is an opt-in, view-only Mac Catalyst and iPhone/iPad build. Existing
browser and gateway clients keep their own negotiation. There is no Electron,
browser extension, separate media socket or third-party desktop account in
this path. The Mac shares one selection from the system picker. Viewing,
system input and audio are separate permissions. This build requests only
viewing. It cannot control the operating system or host across a restart.

## Build and identity

Use the existing Apple build jobs with `BLUEFIN_NATIVE_REMOTE=1` for both
the Rust core and its matching app. Provisioned builds also require
`BLUEFIN_PASSKEY_RP_ID=bluefin.mov`. The iOS and Mac Remote entitlements are
selected only for these builds. The expanded Apple job makes unsigned
candidates. Verify the final signed app, provisioning profile and the
[domain association](../../../docs/NATIVE_PASSKEY_DEPLOYMENT.md) before
enabling distribution. Never infer domain approval from successful compilation.

The existing Connect device identity authenticates the installation.
Remote also requires the personal web passkey's PRF output. AuthenticationServices
must verify the user. The credential identifier, origin and Remote scope
are encoded the same way as in the web vault. A passkey for a different
account produces a different proof. No library token, provisional link or
peer label can substitute for this proof. The private Remote key is scoped
to the call and is never serialized to the journal. The app currently asks
for a new assertion when opening a native call.

Select a confirmed device with a usable route in Remote. On the Mac, choose
**Share this Mac** and a single system picker selection. On the viewer, choose
**View screen** for the Mac. Both sides use the existing Connect routes and
relay policy. Both must have a current route to the installation. Stop on
selection change, pause, retirement, backgrounding or closing the view.
There is no wall-clock session cap. Failure deadlines and frame budgets remain.

## Pipeline

The existing signed screen handshake authenticates the pinned devices and
both personal proofs. A distinct codec introduction then selects H.264.
The signed display grant precedes the first keyframe. The two-to-four frame
window drops raw samples before encoding when needed and preserves reference
frames. Acknowledgement follows the receiver callback. On iOS this reports
decoder consumption, which can include discarding an already decoded picture
when the display layer is busy. It does not prove scan-out.

ScreenCaptureKit supplies video-range NV12 buffers to the Rust VideoToolbox
encoder. Interactive encoding requests low-latency rate control and falls
back to the regular hardware encoder if necessary. Both require hardware.
A native receiver checks the lengths and parameter sets before handing
compressed data to VideoToolbox. The iOS layer accepts decoded buffers.
The qualification renderer instead waits for a Metal command buffer.

## Reproduction

Run the crate tests with `cargo test --locked --lib`. Run the screen gate
from the repository root as described in [its README](../../../gates/screen/README.md).
Build this crate's static library with `cargo build --locked --release --features apple-core`.
On a Mac with matching artifacts in the external Cargo target directory,
compile the three separate qualification programs using these shell commands.

```sh
set -eu
compile_remote_check() {
    xcrun swiftc -swift-version 6 -O -DBLUEFIN_NATIVE_REMOTE \
        -import-objc-header NativeRemote.h ../Sources/NativeRemoteVideo.swift \
        -L "$CARGO_TARGET_DIR/release" -lbluefin_native_remote \
        -framework Security -framework SystemConfiguration -framework Network \
        -framework IOKit -liconv -lresolv "$@"
}
compile_remote_check qa/NativeLoop.swift -o "$CARGO_TARGET_DIR/native-loop"
compile_remote_check -DOWN_WINDOW qa/NativeLoop.swift qa/NativeWindow.swift -o "$CARGO_TARGET_DIR/native-window"
compile_remote_check ../Sources/NativeRemoteSession.swift qa/PasskeyVector.swift -o "$CARGO_TARGET_DIR/passkey-vector"
```

Use macOS 15 or newer. Set a matching deployment target when building. Run
the passkey vector offline. It uses synthetic input and checks a public
derivation fixture plus invalid cases. It never opens a user's keychain.

For network qualification, build `cargo build --release --locked --example lan_fixture`.
Use a fresh private directory at each end and `umask 077`. The fixture
creates a disposable identity pair and test key. Transfer only the named
test inputs over an already authorized private channel. Delete temporary.bin,
viewer.json and host.json from both sides afterwards. Never package those
files. The fixture uses the free project relay for discovery in fallback
and reflect modes. It has no dependency on a paid relay.

- For local testing run `lan_fixture local`, then `native-loop local 1920 1080 120 30`
  in the same directory.
- For two machines run `lan_fixture reflect` on the receiver. Once viewer.json
  appears, copy it and temporary.bin into the Mac test directory. Run
  `native-loop reflect 1920 1080 120 30` or `native-window redraw native 30`
  there. As soon as host.json appears, transfer it atomically to the receiver
  while the Mac program continues. Both streams must pass mutual authorization.
- The owned-window program selects only its own generated panel by process
  and window ID. It cannot select a user desktop. Use `native-window redraw 30`
  for an explicit capture interval or `native-window animation 30` for
  compositor animation. Inspect frame counts and movement independently
  with a decoder on the receiver's generated.h264.
- Reflect mode returns the same pictures over another authenticated call.
  Arrival path counts sample the outbound leg. The return leg reports its
  opening path. Frame age includes both legs and offscreen GPU completion on
  one monotonic clock. It excludes physical input and scan-out. The fixture
  shares test keys out of band and does not qualify personal passkey sign-in.
