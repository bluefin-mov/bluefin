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
selected only for these builds. The normal expanded Apple targets produce
unsigned candidates. Verify the final signed app, provisioning profile and the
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
relay policy. Both must have a current route to the installation. Reconnect starts a new attempt with a fresh route check,
passkey assertion, decoder and display layer. The host must select sharing
again. Stop on
selection change, pause, retirement, backgrounding or closing the view.
There is no wall-clock session cap. Failure deadlines and frame budgets remain.

## Signed device qualification

Use the provisioned project with Associated Domains and Group Activities.
The profiles must cover the actual signed bundle identifiers and the intended
devices. Use the Apple host build environment and the existing external build
directories from [the host instructions](../README.md). Use fresh outputs.
Keep the approved signing team in `BLUEFIN_APPLE_TEAM_ID` outside source.
The optional `BLUEFIN_ALLOW_PROVISIONING_UPDATES=1` allows Xcode to manage
development signing resources. By default no such updates are requested.

From the Apple app directory, run the corresponding host tools.

```sh
export BLUEFIN_APP_PROFILE=provisioned BLUEFIN_NATIVE_REMOTE=1
export BLUEFIN_PASSKEY_RP_ID=bluefin.mov
BuildCore aarch64-apple-ios
BuildCore aarch64-apple-ios-macabi
BuildApps remote-ios
BuildExpandedApple remote-mac-arm64
iphone="$BLUEFIN_APP_OUT/remote-ios/Bluefin.app"
mac="$BLUEFIN_APP_OUT/remote-mac-arm64/BluefinMac.app"
python3 -B ../../tools/verify-remote-apple.py "$iphone" "$mac" --prepare "$RUN/association"
```

The verifier checks each signature and leaf against the embedded profile,
the exact application identifier including its prefix, signing team, dates,
target, RP and signed entitlements. It generates `apple-app-site-association`
in a fresh external directory. The JSON contains only public application IDs.
Use the entire object as the Worker JSON binding `BLUEFIN_REMOTE_WEB_CREDENTIALS`
in the [site release](../../bluefin-gpui/site/README.md#hosting). Never publish
the profiles, certificates or a guessed identifier. Preserve any existing
approved identities. This two-app binding requires a separate review before
adding another client or replacing an existing association.

After publication, run the same verifier with `--check-live` instead of
`--prepare "$RUN/association"`. The direct response and Apple CDN must both
return the expected JSON with no redirects or sign-in. A cached CDN failure
may outlive an origin change. Keep device qualification pending until both
responses match. On the signed devices, verify the passkey prompt, Mac picker,
first displayed frame, disconnect, reconnect and terminal cleanup. Check a
different personal credential is refused and revoking the peer stops playback.
Signed development builds are for local testing only.

## Pipeline

The existing signed screen handshake authenticates the pinned devices and
both personal proofs. A distinct codec introduction then selects H.264.
The signed display grant precedes the first keyframe. The two-to-four frame
window counts both hardware work and unacknowledged packets. Up to two
pictures can be in compression at once. Only raw samples may be skipped.
The ordered output queue holds completed pictures behind any earlier
reference and retires the session on a missing or invalid completion.
Acknowledgement follows the receiver callback. On iOS this reports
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

For a generated source on the same Mac, run `lan_fixture local` in a
fresh private directory followed by `native-loop local 1920 1080 60 60 strict`.
Omit `strict` to compare the ordinary Mach wait with a strict dispatch timer.
This changes only the generated source in the test. Check that submitted,
backpressure and missed deadlines add up to planned frames, including the
two-second warm-up. Achieved FPS excludes warm-up. A successful exit checks
ordered delivery of admitted frames. It does not guarantee the target rate.

For a Mac-only capture comparison, create a fresh local fixture for each
run using `lan_fixture local`. Run `native-window local redraw 30` then
`native-window local redraw visible 30` in the second fixture. The visible
option temporarily shows the generated nonactivating panel on the display
with the highest reported refresh rate. It never changes the source filter.
Use an unlocked desktop. Check panel visibility and screen refresh in the
result before classifying a run. The measurement ends at offscreen Metal
completion and does not qualify a phone, a physical display or input latency.
