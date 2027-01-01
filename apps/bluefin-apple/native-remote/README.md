# Native Remote for Apple devices

This opt-in build adds Mac Catalyst hosting and iPhone, iPad and Mac
viewing. The Mac shares a system picker selection. The apps use Bluefin
Connect for authenticated video, control and audio. Each service requires
both peers to agree. Browser and gateway clients keep their own negotiation.
The provisioned native path needs no browser, extension, separate media
socket or third-party desktop account. An experimental
[personal build](BrowserApproval.md) uses a system browser for fresh
passkey approval on each end. Both profiles transport media via Connect.

## Native Personal setup

For an existing personal Connect installation, use the personal profile with
`BLUEFIN_NATIVE_REMOTE=1` and `BLUEFIN_NATIVE_PERSONAL_REMOTE=1`. Leave the
browser domain, browser owner key and passkey RP settings unset. This path
uses local device authentication. Library membership grants no screen access.

1. On your first Mac, choose **Remote → Set up this Mac**. Only choose
   **Create new personal account** for a new owner. An existing account needs
   its administrator or its original recovery material.
2. Record the eight groups of the recovery code offline. Save the encrypted
   file separately. Reopen it and enter the code on the same Mac. The app
   checks both parts and verifies the original account before activation.
   **Continue an unfinished setup** resumes this check after a restart.
   Discard is available only before the membership transaction is staged.
   The initial file alone cannot restore subsequent account history.
3. Link the phone to this Mac in Connect. In **Remote → Personal devices**,
   select the phone on the Mac and show its code. On the phone select the Mac,
   scan the code and compare the screens before approving on both devices.
4. On the Mac, choose what to share and which controls to allow. On the
   phone, choose that Mac and confirm access. Stop sharing on the Mac when
   finished. Each screen grant is separate from membership.

These steps describe the native setup flow. They do not establish hardware
qualification, automated recovery on another Mac or synchronization of later
membership changes across previously linked phones.

## Approve a remembered browser

Use a Mac with an active native administrator and a paired browser. Open the
intended connected library on the Mac. In **Remote → Personal devices**, choose
the paired device, then **Review browser**. In the remembered browser's Connect
panel, choose **Request browser approval** for the Mac. Check both groups of
the browser label and the library server on the Mac before approving locally.
Cancellation before confirmation creates no membership. For an interrupted
approval, return to the same device and repeat the request after recovery.

The receipt pins the signed enrollment for this server. A receiver must
already have independent custody of the matching history and a separate
library grant. Upgrade receivers before issuing receipts to updated clients.
Older receivers reject the new signed proof. There is no unsigned retry.
The browser gets no administrator or screen rights through this flow.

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
peer label can substitute for this proof. The personal Remote key stays out of
the Connect journal. Each viewer opening and initial host enrollment
requires a verified personal assertion.

## Native account channel

With the Rust `apple-core` feature, a platform adapter can construct
`Owner::personal(device, ledger, policy)` using its reopened protected ledger
and the resource owner's current policy receiver. The constructor checks that
the installation belongs to a live Personal or Administrator member and that
the policy has the same independently confirmed checkpoint. A changed or dropped
publisher ends the call, including if the old value is restored immediately.
The existing native stream still negotiates input and audio separately.
Native video requires RemoteView and native PCM also requires RemoteAudio.

The `personal_review::PersonalReview::reopen` adapter uses the same existing
`Ledger::open` storage verifier. It requires the platform's released vault key
and an independently protected checkpoint, plus the exact linked peer, role
and requested services. It never creates a missing ledger, retrieves a key,
chooses an account history or issues a resource grant. Its one-use review
exposes the details for native UI confirmation. Confirmation compares every
detail and rechecks policy freshness after the UI wait. The returned Owner
retains the selected peer certificate, role and rights. Native Call refuses a
different peer or role and any broader service offer before listening or dialing.
The stream checks the binding again before authentication. Cancelling drops it.
The platform must not derive the trusted checkpoint from the ledger it opens.

The adapter must perform local user verification, protect the wrapping key,
confirm the trusted checkpoint, and obtain the owner's exact host grants before
calling this API. It must publish changes when membership or resource authority
changes. Opening a ledger or linking a device grants no screen permission.
This API does not issue accounts, import passkey material or create recovery
credentials. Saved passkey verifiers are unavailable for this owner type.

The current Swift bridge and web profile still select their existing passkey
or browser approval mode. They need an account custody and consent adapter
before they can select this constructor. Compilation and local loopback tests
cannot qualify those UI flows or platform credential isolation.

## Start and stop a share

Choose a confirmed personal device with a usable route in Remote. On the
Mac, select any optional permissions before choosing **Share this Mac**.
Use the system picker to choose a screen or window. On the viewer, select
**View screen** for that Mac. Both peers use their current Connect routes
and relay policy. A library invitation grants no desktop privileges.

- **Allow keyboard and pointer control** requires macOS permission to
  post events and a single full, unmirrored display. The pointer maps
  to that display. Keyboard events target the focused application, even
  on another display. Sharing an individual window disables input.
  On the viewer choose **Control** after receiving a picture. Switch to
  **View only** to release held inputs. Touch supports tap, two-finger
  secondary tap, dragging and scrolling. Hardware keyboard, mouse and
  trackpad events share the same scoped input protocol. A controller
  maps the D-pad and left stick to arrows, A/B to Space/Escape, X/Y to
  X/Y, shoulders to Q/E and Menu to Return. Center the stick after
  attaching a controller or returning to the app. Already held buttons
  stay suppressed for that controller until released. The D-pad takes
  precedence on each axis. Controllers and the keyboard share one set
  of keys. Analog passthrough, separate seats and haptics remain open.
- **Share system sound** and **Play shared sound** must both be enabled
  for audio. Capture excludes the sharing app and uses no microphone.
  System sound may include audio outside a selected window.
- **Allow this device to reconnect** keeps the selection and personal
  proof in memory between connections to the same device while the share
  remains active. The viewer starts a fresh attempt with its passkey.
  Each attempt checks the current link, authenticates both peers and
  negotiates rights again. A stopped share cannot resume after reboot.
  Leaving Remote, stopping sharing or changing the selection retires it.
  There is no session duration cap. Failure deadlines still apply.

## Saved Mac shares

In the opt-in Catalyst build, **Restore sharing when Bluefin opens** is
a separate host decision. Select the intended device and a full display.
Enable **Connect to a saved Mac share** on the viewer. Both actions require
the personal passkey for enrollment. Only after an authenticated session
starts does the host store a verifier scoped to the ordered installation
identities and certificate pins. Storage requires device-local Keychain
protection and Secure Enclave wrapping. No raw passkey output is saved.

Bluefin can reopen the listener after login when the app becomes active.
The approved viewer, installation, display identity, geometry, OS access
and Connect link must still match. The negotiated service set bounds
subsequent offers. A changed display or missing serial prevents restoration.
Use **Stop and remove** in the app banner to revoke. Pausing Connect,
forgetting the viewer or signing out also removes the saved share.
Bringing Bluefin to the background stops the host. This does not install
a login item or provide access at the login screen.

After a clean disconnect with video, an active saved viewer can make up
to three fresh attempts. Each uses a new wire grant and new media surfaces.
A failed authentication, changed link or cancellation ends recovery.
The saved-share path still needs signed physical qualification, including
Keychain deletion and restoration across an actual reboot.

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
first displayed frame, disconnect, reconnect and terminal cleanup.
Check view-only, input only, sound only and both optional permissions.
Verify releases during an active drag and keypress on peer loss, capture
stop and permission withdrawal. Check sound and video sync on both
direct and relayed connections. Check a
different personal credential is refused and revoking the peer stops playback.
Signed development builds are for local testing only.

## Pipeline

The existing signed screen handshake authenticates the pinned devices and
both personal proofs. A distinct codec introduction then selects H.264.
The signed display grant precedes the first keyframe. The two-to-four frame
window reserves capacity before handing a raw picture to hardware and counts
both hardware work and unacknowledged packets. Ordered completion transfers
the same credit to the transport queue. Receipt timings include compression
from raw-picture admission. Each call permits one hardware encoder. Up to two
pictures can be in compression at once. For frame intervals below 10 ms,
the sender can overlap one additional packet when the last receipt took
less than two intervals. The four-frame maximum still applies. Only raw samples may be skipped.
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

The signed display grant carries the intersection of the offered rights.
The viewer must acknowledge a decoded frame before input is admitted.
The receiver rejects out-of-order key and button edges. Adjacent pointer
motion can coalesce, with no coalescing across an edge. Input older than
100 ms in the local queue closes the connection. Rust attempts to release
held inputs on cancellation and the host adapter retries pending releases
at teardown within the OS permission boundary.

The audio path uses 48 kHz stereo 16-bit PCM in 10 ms packets, about
1.54 Mbit/s before framing. The sender keeps at most four packets and
drops stale audio. The receiver uses video timestamps and a bounded
playout timeline. Verify audible synchronization separately on hardware.

## Reproduction

Run the crate tests with `cargo test --locked --lib`. Run the screen gate
from the repository root as described in [its README](../../../gates/screen/README.md).
Build this crate's static library with `cargo build --locked --release --features apple-core`.
On a Mac with matching artifacts in the external Cargo target directory,
compile the separate qualification programs using these shell commands.

```sh
set -eu
compile_remote_check() {
    xcrun swiftc -swift-version 6 -O -DBLUEFIN_NATIVE_REMOTE \
        -import-objc-header NativeRemote.h ../Sources/NativeRemoteVideo.swift ../Sources/NativeRemoteAudio.swift \
        -L "$CARGO_TARGET_DIR/release" -lbluefin_native_remote \
        -framework Security -framework SystemConfiguration -framework Network \
        -framework IOKit -liconv -lresolv "$@"
}
xcrun swiftc -swift-version 6 -O -DBLUEFIN_NATIVE_REMOTE \
    ../Sources/NativeRemoteControls.swift qa/NativePadTest.swift -o "$CARGO_TARGET_DIR/pad-test"
"$CARGO_TARGET_DIR/pad-test"
compile_remote_check qa/NativeLoop.swift -o "$CARGO_TARGET_DIR/native-loop"
compile_remote_check -DOWN_WINDOW qa/NativeLoop.swift qa/NativeWindow.swift -o "$CARGO_TARGET_DIR/native-window"
compile_remote_check ../Sources/NativeRemoteHostInput.swift qa/HostInputTest.swift -o "$CARGO_TARGET_DIR/input-test"
compile_remote_check qa/NativeAudioTest.swift -o "$CARGO_TARGET_DIR/audio-test"
compile_remote_check ../Sources/NativeRemoteHostInput.swift ../Sources/NativeRemoteSession.swift qa/PasskeyVector.swift -o "$CARGO_TARGET_DIR/passkey-vector"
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
ordered delivery of admitted frames. After the encoder flush, local and
reflect runs allow up to three seconds for the expected number of pictures
to finish. The throughput interval ends before this wait. Compare
`drain_us`, `expected`, `finished`, `discarded_reference_frames`, and
`metal_frames`. For a diagnostic that deliberately stresses recovery, append
`exercise-recovery` to count discarded pictures separately. An unaccounted
picture still fails the run. A successful exit does not guarantee the target
rate, physical presentation or zero drops.

Check the counters in an individual strict native-loop log with
`python3 -B qa/benchmark/stream.py loop.log --exit-code "$result"`.
Save the actual producer exit code in `result` immediately after the
run. Add `--receiver receiver.log` for a matching reflect run. The
checker reconciles source slots, drained pictures, discarded references,
path counts and return receipts. The supplied logs do not authenticate
devices or prove physical performance.

Append `services` after `strict` to send silent PCM packets and simulated
control edges alongside generated video, for example
`native-loop local 1920 1080 60 30 strict services`. The sink counts
these events without posting input to the desktop. The offline adapter
programs exercise a simulated desktop and an offline audio engine.

For a Mac-only capture comparison, create a fresh local fixture for each
run using `lan_fixture local`. Run `native-window local redraw 30` then
`native-window local redraw visible 30` in the second fixture. The visible
option temporarily shows the generated nonactivating panel on the display
with the highest reported refresh rate. It never changes the source filter.
Use an unlocked desktop. Check panel visibility and screen refresh in the
result before classifying a run. The measurement ends at offscreen Metal
completion and does not qualify a phone, a physical display or input latency.
