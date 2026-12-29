# Bluefin for Apple devices

A native SwiftUI client with a Rust protocol and playback core. The source is
under development. There is no published app, TestFlight build, or complete
device qualification yet.

## Implementation

Rust validates server addresses, authenticates users, reads the library,
negotiates a conservative device profile, and reports playback sessions. The
Swift shell uses Keychain, SwiftUI, AVPlayerViewController, AVAudioSession, and
the system Now Playing and remote command APIs. Artwork uses a bounded memory
cache, same-origin authenticated requests, and native thumbnail decoding.

Library and device-file playback use AVFoundation. On iOS and tvOS 18 or
later, the main project also includes [AetherEngine](PlaybackLicenses/Sources.txt)
with FFmpeg for on-device Matroska playback. Eligible files are repackaged for
AVPlayer from a session-local proxy. See the [playback guide](../../docs/PLAYBACK_AND_TRANSPORT.md)
for fallback and cache behavior.

The official YouTube video adapter uses Apple’s WKWebView on iOS, Mac Catalyst and visionOS to render YouTube’s visible IFrame Player,
with its controls, ads and branding. It stops when dismissed or backgrounded;
tvOS can browse checked channel and playlist metadata and keeps playback links external. YouTube media never enters the library
streaming, download, transcoding or watch-history path. Library streams that the device cannot play can request a
compatible stream from the server. Qualify HDR, Dolby Vision, Atmos and AV1 on
each device before advertising support.

The main iOS and tvOS projects target version 18. For iOS and tvOS 15–17,
generate from `project-legacy.yml` to use AVPlayer and server compatibility
streams. Older 32-bit iOS hardware and Apple TV generations without tvOS
cannot run these targets. Simulator success cannot qualify hardware decoding,
HDR output, AirPlay, PiP, or Siri Remote behavior on a physical Apple TV.

## Shared GPUI interface

The iOS, iPadOS and Mac Catalyst apps can present the same Rust GPUI
WebAssembly release as the browser. From this directory, stage the contents
of a trusted Bluefin GPUI web release before the normal Xcode build.

```sh
tools/stage-gpui-web.sh /path/to/bluefin-gpui-web
xcodegen generate
```

Use the unpacked release directory containing `index.html`, `bluefin_gpui.js`,
`bluefin_gpui_bg.wasm`, `LICENSE` and `font-notices.txt`. Releases that import
wasm-bindgen snippets also need `snippets/<package-hash>/*.js` and
`media-worker.js`. The stager copies the referenced modules with their relative
paths intact. It uses the release README for credits or the adjacent GPUI
source README if necessary. Generated files in `GPUIWeb/dist` are ignored by
Git. A fresh checkout without staged assets retains the native app alone.

To open GPUI at launch on iPhone or iPad, append
`'OTHER_SWIFT_FLAGS=$(inherited) -DBLUEFIN_GPUI_FIRST'` to the
`xcodebuild` command after staging the release. **Settings → Switch to Apple
interface** returns to the native library for the rest of that session.
Without the bundle, Bluefin opens the native library directly. The separate
[Metal TV project](../bluefin-gpui/tvos/README.md) opens GPUI with a fixed
sidebar. It needs no extra launch flag.

### Shared video rooms

Stage the player before generating either Apple project. The GPUI iPhone and
Apple TV builds link the same Rust mesh builder, WGSL shaders, lights, camera
and fixed seat layout that the browser uses. AVFoundation remains responsible
for decoding and progress. Core Video supplies a Metal texture for each new
frame. A fixed seat uses the same decoder while the first pipeline compiles
or when a stream does not expose a texture.

Build the room library for the same target as the Apple core. Pass its
absolute path as `BLUEFIN_ROOM_LIB` to `xcodebuild`. For example, run
`tools/build-rooms.sh aarch64-apple-ios-sim` with the matching Rust target
installed. For Apple TV use `aarch64-apple-tvos` or
`aarch64-apple-tvos-sim` with nightly Rust and its rust-src component.
Use the GPUI TV project with the matching `BLUEFIN_TV_GPUI_LIB`.
Rebuild both Apple libraries after changes to the TV playback interface.

For release checks, start a local episode and a movie. Confirm moving video
in Den and Penthouse respectively, then switch rooms without a timeline
jump. Test Native and return, minimize and restore on iPhone, and Back to
the TV catalog. On a Siri Remote, swipe to look around, hold Select and
swipe vertically to zoom, then release and swipe to look around again.
On a button remote, select Zoom, press Up or Down, and select again to
keep that magnification. Run `GPUIRemoteInputTests` for drag cancellation,
click handling, and bounds.

To reopen GPUI, choose **Settings → Experimental → Open Bluefin GPUI**. In a release
with the **Bluefin Connect** action, tap it to open the native Connect sheet
for the current account. Choose **Invite a device**. Enter the six letters
and numbers on the other device. The dash appears automatically. Choose
**Connect**, then confirm the comparison on both devices when the
characters match. **QR options → Copy six characters only** copies the
public locator for this flow.

To connect a browser on the same phone, choose **Copy for Bluefin** in
the app, then **Paste** and **Connect** in the browser. Copy puts the
private invitation on the local clipboard until expiry. The browser
derives the device’s six-character label locally. Keep the invitation
private. A QR or private link also skips the live comparison. The request
is saved locally and resumes when both devices are reachable.

For library access while this app is closed, choose **Invite through
selected library** from a connected account. This gives the recipient
access to the selected library account. The library handles the
single-use invitation and must stay reachable. Use **Copy for Bluefin**
or scan the QR code. To pair with this device and offer its library
instead, enable **Share selected library** before inviting. For a NAS approval
code choose **More ways to connect**, enter it and choose **Use as a
library approval code**.

For Bluetooth discovery, choose **Share nearby** on an inviting iPhone or
iPad, then **Find nearby** on the receiving device. The one-minute session
exposes only the public locator. Apple TV can receive a locator. Both
devices still need network access for the authenticated exchange.

Test in both directions with disposable profiles. After linking, relaunch
the TV app and reopen the browser with its original passkey. Check the
device count and remove the test peer. A physical remote is needed to
judge finger travel. The simulator remote supplies button events. Replay
the short strokes and fast flicks in `GPUIRemoteInputTests` as well.

The shared client can detect this host with
`window.location.protocol === 'bluefin-gpui:'`. During the tap, dispatch
`window.dispatchEvent(new Event('bluefin-connect'))`. A main-frame script
in WebKit’s isolated content world checks user activation and sends only
`null` to Swift. The host requires the exact active document and session
origin. This one-way action only presents the native sheet. Invitations, QR
images, codes and account credentials stay in the Apple app.

WebKit runs the bundled client on a fresh app-only origin for each account.
The host retains validated public source switches, layout, sport order and
public favorites across presentations. It never copies the browser's full
storage. Approved publisher media, art and podcast directories can supply
public content. Publisher links require confirmation.

The app projects signed-in library pages into temporary handles. The player,
credentials, artwork fetches, channel favorites, recording timers and request
tickets stay in the native host. Changing accounts invalidates these handles.
The app also provides bounded public reads for the guide, books and sports.
The media worker cannot run on the private origin. The separate
[Metal TV build](../bluefin-gpui/tvos/README.md) uses the same Rust view in a
UIKit window with Siri Remote controls. Neither build hosts a full server.

For the focused app-hosted checks, use the matching simulator Rust archive
and the normal Apple legal resources tool and file lists. The build helpers
prepare these automatically. For a direct Xcode invocation from this directory,
set `CACHE` to an absolute build directory outside the checkout, `SIMULATOR_ID`
to an arm64 iOS simulator ID and `IOS_SIM_LIB` to the Rust archive directory.

```sh
cargo build --release --locked --manifest-path ../../gates/apple-legal-resources/Cargo.toml \
  --target-dir "$CACHE/legal"
LEGAL="$CACHE/legal/release/bluefin-legal-resources"
"$LEGAL" --xcode-filelists "$PWD/../../docs/legal/bluefin-clients" "$CACHE/lists"
xcodebuild -project Bluefin.xcodeproj -scheme Bluefin \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -derivedDataPath "$CACHE/ios" \
  ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO \
  BLUEFIN_RUST_LIB_DIR="$IOS_SIM_LIB" BLUEFIN_LEGAL_RESOURCES_TOOL="$LEGAL" \
  BLUEFIN_LEGAL_FILELIST_DIR="$CACHE/lists" test -only-testing:BluefinTests/GPUIWebHostTests
```

With assets staged, the app-hosted tests wait for the GPUI canvas and input
handler, check the Connect event with and without simulated user activation,
verify script and connection restrictions, then reorder two tabs through
Rust's keyboard handler. Check for zero skipped tests when validating a
packaged build. To test an updated bundle, repeat the staging command and
the Xcode test above. Check the button itself by tapping **Bluefin Connect**
once and confirming that **Enter a code** and **Show my code** are available.

## Build with Xcode

Install Xcode and XcodeGen. The Rust workspace is standalone, so building this
client does not compile or link the Ferrofin server workspace.

Build the Rust library for the exact destination, then generate the Xcode
project with `xcodegen generate`. Open `Bluefin.xcodeproj`. Set
`BLUEFIN_RUST_LIB_DIR` to the directory containing the matching
`libbluefin_apple_core.a` using an untracked local configuration or the
`xcodebuild` command line. Choose the Bluefin scheme for iPhone/iPad or
BluefinTV for Apple TV. Personal signing/team identifiers stay outside source.

Supported Rust artifact targets are `aarch64-apple-ios`,
`aarch64-apple-ios-sim`, `aarch64-apple-tvos`, and
`aarch64-apple-tvos-sim`. Intel simulator libraries have not been delivered.
See [the Rust contract](rust/README.md) for build and FFI details.

For a simulator build, for example:

```sh
xcodegen generate
xcodebuild -project Bluefin.xcodeproj -scheme Bluefin \
  -destination 'platform=iOS Simulator,id=YOUR_DEVICE_ID' \
  -derivedDataPath YOUR_BOUNDED_BUILD_CACHE \
  CODE_SIGNING_ALLOWED=NO \
  BLUEFIN_RUST_LIB_DIR=YOUR_ARM64_IOS_SIM_LIBRARY_DIRECTORY build
```

Run the Bluefin scheme's unit tests with the same settings and the `test`
action. With the delivered arm64 libraries, explicitly set `ARCHS=arm64` and
`ONLY_ACTIVE_ARCH=YES`. A Release test invocation also needs
`ENABLE_TESTABILITY=YES`; keep retained release app bundles separate from test
hosts and their XCTest payload. Use the admitted Apple executor for simulator
and physical-device interactions. tvOS remote UI acceptance requires an actual
Apple TV or an explicitly admitted simulator interaction path.

The Foundation-only playback lifecycle also has executable host checks. Build
`Sources/Models.swift`, `Sources/PlaybackLifecycle.swift`, and
`tools/LifecycleChecks.swift` together with `swiftc -parse-as-library`, placing
the executable and module cache in the bounded build cache. These exercise the
production lifecycle helper, including ordered teardown before logout,
cleanup after reporting failure, cancelled preparation, and ownership transfer.
They do not substitute for AVPlayer or simulator acceptance.

`tools/StoreLifecycleChecks.swift` separately compiles with those two production
sources plus `Sources/LibraryStore.swift` and `Sources/MusicLibraryModel.swift`.
It substitutes host-only network,
Keychain and player adapters while executing the real store dismissal and
sign-out methods. It holds an in-flight report, closes the player, signs out,
and verifies captured-account cleanup completes before logout. It also checks
that cleanup failure remains visible after dismissal. Compile each check as a
separate executable, since each defines its own entry point.
Run the store executable with `--vault-failure` to check that failed Keychain
deletion preserves the saved account, reports the failure and allows sign-out
to succeed on retry. Its Keychain adapter never accesses a real saved account.

## Updating a paired device

Use the CoreDevice identifier from `xcrun devicectl list devices` to distinguish
phones with the same name. Use a signed app for the matching platform.

For a distributed update, follow the [release trust guide](../../docs/bluefin/post-quantum-trust.md).
Use a separate protected checkpoint for each device and channel. Set
`PLATFORM` to `ios` or `tvos` and `BUILD` to the positive integer in the
final app's `CFBundleVersion`. Generate the following inventory before offline
signing. Keep the signed bundle unchanged through installation.

```sh
python3 tools/release_bundle.py "$SIGNED_APP" "$PACKAGE"
"$TOOL" sign "$PLATFORM" "$BUILD" "$EXPIRES" "$PACKAGE" < "$OFFLINE_SEED" > "$SIGNATURE"
```

On the trusted deployment host, supply the independently installed verifier,
publisher pin and confirmed current build. The installer checks the publisher,
build and exact private copy before handing that copy to CoreDevice.

```sh
python3 tools/install-device.py "$DEVICE_ID" "$SIGNED_APP" --signature "$SIGNATURE" \
    --verifier "$TOOL" --publisher-pin "$PIN" --installed "$INSTALLED" --state "$STATE"
```

For an [enrolled development phone](../../docs/bluefin/phone-renewal.md),
install the updated worker and its helpers first. It keeps the approved copy
while the phone is offline, retries through CoreDevice and records the floor
automatically after readback. A queued result still means delivery is pending.
Do not issue another record command for that phone.

For standalone installs, confirm the new build on the target.
Only then record it using the previous
installed value and the original signed inventory.

```sh
"$TOOL" record "$PLATFORM" "$INSTALLED" "$PIN" "$SIGNATURE" "$PACKAGE" "$STATE"
```

The installer reserves the new build in `$STATE.deployment` before handoff.
A timeout requires reconciliation. If the old build is independently confirmed
to still be installed and the transfer is finished, archive the pending
reservation before retrying. Preserve the original checkpoint throughout.

For an explicitly local Xcode development build with a development profile,
use this command. This path does not consume a distributed package. Do not
use it in a peer update or release job.

```sh
python3 tools/install-device.py --local-development --recover-wireless "$DEVICE_ID" "$SIGNED_APP"
```

For development builds, the installer checks the app and each embedded
profile. It requests fresh profiles from Xcode when needed and selects the
latest eligible expiration. Use `--signing-project` and `--signing-scheme`
when the project or scheme is ambiguous. Re-signing uses a temporary copy
and verifies that entitlements remain unchanged. If renewal fails, the
existing installation stays in place. Apple controls the validity period.

The optional recovery flag permits one restart of the current Mac login's
Apple remote pairing service when Xcode reports a paired developer device
unavailable without a transport. It can briefly interrupt other wireless
developer connections on that Mac. Omit the flag while another install or
debug session is running. The tool verifies pairing and platform, then
asks CoreDevice to install directly over the available transport. A separate
lock-state query is unnecessary. If the install itself reports that the
device has not been unlocked recently, unlock it once and retry over Wi-Fi.
The tool never unpairs a phone, removes an app, or resets its data.

## Signing profiles

The web player uses browser passkeys independently of Apple signing.
Native development builds use the public bundle prefix `mov.bluefin.app`.
An earlier development build with a different identifier has separate app
storage and Keychain services. Keep access to the previous build until you
can reconnect and verify your libraries. Configure the signing team locally.

The current [built-in-key Connect contract](../../docs/BLUEFIN_IDENTITY_CONNECT.md)
controls primary enrollment. The passkey ceremony and associated-domain details
below apply to retained legacy compatibility. They are not prerequisites for
normal device-key Connect or evidence that free-team signing is impossible.
Qualify actual signing and installation separately. Existing prepared legacy
Finish requests and revocation custody keep their original recovery rules.

The normal `project.yml` retains SharePlay and the Apple TV Top Shelf extension.
Signing those capabilities requires a compatible provisioning profile.
For development teams with a provisioned extension and shared Keychain
but no App Group, use `project-shelf.yml` or `project-gpui-shelf.yml`.
The extension builds an Actions carousel with up to six titles from Continue
Watching, Up Next and Recently Added. Episodes stay linked to the exact
playback item even when they use the series logo or backdrop. Artwork is
composed in the app and delivered as bounded inline JPEGs for both screen
scales. Home cannot rely on file URLs inside the extension's sandbox. Keep
credentials, server addresses and video data out of the image URLs.
Standard and wide brand assets cover the case where no snapshot is available.

To qualify Top Shelf on a physical Apple TV, put the app in the first row.
Open a test library, return Home, and focus the app. Check that the actual
shelf displays artwork and legible text. Press Up to check Play and More
Info, and verify that neither navigation arrow covers any text. Check that
a refresh during cold launch preserves the action, then sign out and check
that the old action is rejected. A delivery receipt in the development
extension confirms item construction only.

A free Personal Team can use the separate iPhone, iPad and Apple TV
development profile with this command.

```sh
xcodegen generate --spec project-personal.yml
```

This generates `BluefinPersonal.xcodeproj` with the same Bluefin and BluefinTV
schemes and bundle identifiers. It keeps the existing app data on an eligible
in-place update signed by the same team. The profile omits the SharePlay flag,
uses an empty application entitlement file, and does not embed the TV Top Shelf
extension that requires an App Group. The TV settings already hide Top Shelf
when its shared directory is unavailable. The existing Watch and widget targets
remain part of the iPhone app and still require valid development provisioning.

QR invitation handling, the Rust mesh connection and Keychain custody use the
same source in both profiles. Native passkeys use AuthenticationServices on
iOS/iPadOS 16+, tvOS 16+, Mac Catalyst 16+ and visionOS. The signed distribution
must package its `BluefinPasskeyRelyingPartyID` and associated `webcredentials`
domain with a compatible provisioning profile and domain association. A missing
native identity fails before Begin consumes an invitation. A Personal Team build
with empty entitlements cannot claim native passkey support.

Connect obtains ceremony options through the pinned post-quantum mesh channel,
asks for the existing account password inside Bluefin only when creating the
first passkey, then automatically presents the system passkey sheet and submits
the original device's signed Finish. The app opens no browser and asks for no
server URL. The native user handle is derived locally from the pinned NAS and
account binding; another NAS cannot request or overwrite that passkey. Each
assertion must return the expected user handle before it leaves the native
provider. Cancellation keeps the same claim for explicit Resume; a lost Finish
reply replays the exact protected request before another passkey prompt. Older
servers that require browser enrollment report an update requirement.

These source settings do not establish successful signing, installation, or
physical-device qualification. AuthenticationServices requires the associated
domain even though application requests travel through the mesh; see Apple's
[passkey support documentation](https://developer.apple.com/documentation/authenticationservices/supporting-passkeys).

Set `BLUEFIN_APP_PROFILE=personal` when using `BuildApps.rs` with the personal
project. The default `provisioned` profile selects `Bluefin.xcodeproj`. Both
helper modes retain unsigned candidates. Device signing remains a separate
operation with the developer's own team and valid provisioning profiles.

The profile uses XcodeGen's documented
[include replacement rules](https://github.com/yonaskolb/XcodeGen/blob/master/Docs/ProjectSpec.md#include)
so the inherited SharePlay flag and TV extension dependency are replaced, not
appended. A Personal Team development build does not enable TestFlight, public
over-the-air distribution, or App Store submission.

## Development reuse

For release candidates, compile `tools/BuildCore.rs` with stable Rust into your
bounded build cache, then run it from this directory. Set `CARGO_TARGET_DIR` and
`BLUEFIN_CORE_OUT` to absolute cache/deliverable paths outside source. An optional
argument selects one of the four Apple targets. This helper selects the matching
Xcode SDK, keeps the OS 15 deployment floor and remaps source, home, toolchain and
cache paths in Rust output. Use `CARGO_ENCODED_RUSTFLAGS` for additional flags.
`CARGO_BUILD_JOBS` accepts 1 through 4 and defaults to 2. Use 1 on a
memory-constrained Mac; the same limit applies to the prerequisite checks.
Point Xcode's `BLUEFIN_RUST_LIB_DIR` at the matching retained candidate directory.
Audit the final bundle too; compiler path remapping is not a secret-data scan.

After generating the project, compile `tools/BuildApps.rs` into the build cache.
Set `BLUEFIN_XCODE_DERIVED`, `BLUEFIN_APP_OUT` and `BLUEFIN_CORE_OUT` to absolute
paths outside source, then run the helper from this directory. Without a TestFlight selection, it builds the
four unsigned arm64 Release applications and retains bundles outside derived
data. Optional `ios-sim`, `ios`, `tvos-sim` or `tvos` selects one target. Existing
candidate bundles are preserved; choose a fresh output directory for a new set.
Use fresh derived data for retained application bundles too. The helper rejects
stale XCTest bundles and externally staged model test fixtures in app output.

Explicit `testflight-ios` and `testflight-tvos` selections archive and export
provisioned device applications for external TestFlight testing. They require
an admitted native Apple executor, team/build inputs and fresh output paths.
See [the TestFlight release guide](TESTFLIGHT.md) for the signing, upload,
encryption-declaration and physical acceptance requirements. No upload occurs
in the build helper. `BLUEFIN_XCODE_JOBS` selects the positive parallel job count
allowed by the build owner; it does not grant resources.

`BuildCore.rs` first runs the [native dependency boundary check](../../gates/client-boundary/README.md).
Provider discovery adapters and their administration code belong to the server
and web administration application. Native clients may consume generic Bluefin
results/actions only when the server enables and authorizes them. No provider
connector, credential, mapping or direct request implementation belongs here.

Lustr was inspected at commit `240e08d91d4aed0299639f6f11fd522912b248f9`.
Its current compiler is a Linux x86_64 Rust subset with no async, unsafe, or
general proc-macro support. It cannot compile this client's FFI, Reqwest, or
Iroh dependency graph. Its own documentation reports slower generated program
execution. It is not used as an Apple release compiler or represented as a
measured speedup here. A future portable, dependency-free policy module can
be checked against Lustr only after a parity benchmark proves a useful loop.

Build paths, signing configuration and runtime server addresses are supplied by
the developer's environment. Keep deployment records outside the checkout.

## Upstream review

Ferrofin source baseline is `b7d124a22d49bacf19f6c3c940333f508d647fb6`.
The app uses the Jellyfin HTTP contract rather than linking server crates or
adopting a live database. The live deployment review is retained privately;
its local topology, user accounts, credentials, and catalog are not fixtures
in this repository.

These are feature references, not claims that their implementations were
copied or that Bluefin has reached parity:

| Reference | Useful behavior | Bluefin status |
| --- | --- | --- |
| [Swiftfin](https://github.com/jellyfin/Swiftfin) and its [player comparison](https://github.com/jellyfin/Swiftfin/blob/main/Documentation/players.md) | Native Apple navigation, AVPlayer integration, system AirPlay, frame-rate matching tradeoffs | Native shell implemented; physical playback/system-feature acceptance pending |
| [Streamyfin](https://github.com/streamyfin/streamyfin) | Downloads, intro/credits skipping, trickplay, request workflows | Verified audio-download implementation; intro/credits and trickplay remain gaps. Provider discovery stays server/web only; native clients consume authorized generic results. |
| [Moonfin](https://github.com/Moonfin-Client/Moonfin-Core) | Household profiles, discovery, synchronized settings, watch together | Reviewed; server-specific integration and authorization remain unqualified |
| [Finamp](https://github.com/jmshrv/finamp) | Gapless music, offline queue/progress, ReplayGain, CarPlay | Dedicated music, verified offline audio, queue preloading and metadata gain implemented. Acoustic gapless and provisioned CarPlay journeys remain unqualified. |
| [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/) | Native navigation, focus, accessibility, motion and platform controls | System controls used; Dynamic Type, VoiceOver, remote focus and Reduce Motion require device QA |

The source includes Live TV and guide navigation, chapters, track/quality
renegotiation, music queue preloading, sports, trailers and authorized Sing
packages. Each still needs the relevant connected-server and device journeys.
Native offline HLS downloads, DVR management, trickplay, intro/credits skipping,
video episode autoplay, household switching and full preference synchronization
remain gaps. Premium parity and performance require measured acceptance.

Audio details use the negotiated source-track index, or an unambiguous server
default. An unknown selection never borrows the first track's quality badge.
Hi-Res Lossless describes known 24-bit-or-higher lossless source audio above
48 kHz. Server conversion and Sing processing are labeled separately; the
current output route, sample rate and channel count do not prove bit-perfect
or lossless wireless output.

## Private distribution

Private external TestFlight testing and App Store distribution require an eligible
paid Developer Program membership. An external group can use email invitations
without a public tester link. A free Personal Team cannot use
TestFlight. Its on-device provisioning expires after seven days. A paid
Developer Program membership enables TestFlight, where each build expires
after 90 days and must be replaced with a newly uploaded build.

A remote Mac can build, sign, and upload replacements using supported Apple
tooling after signing access and distribution ownership are established.
The build helper does not perform enrollment, payment, signing credential
export, upload, tester invitations, scheduling or automatic build renewal.

Bluefin is the intended organization brand. Apple requires a verified legal
entity and normally a D-U-N-S Number for organization enrollment. Individual
memberships use the person's legal name; changing the Apple Account display
name does not change the App Store seller name. One Apple Account may belong
to multiple teams. A registered trade name can be an organization's developer
display name, while its legal entity remains the seller. Do not invent legal
entity details or enter an alias as the account holder's legal name.

Sources: [account comparison](https://developer.apple.com/help/account/basics/about-your-developer-account),
[TestFlight overview](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview/),
[developer names](https://developer.apple.com/help/app-store-connect/create-an-app-record/set-your-developer-name),
[enrollment](https://developer.apple.com/help/account/membership/program-enrollment/).

## Output ownership

Keep source in a checkout, generated outputs in bounded external storage,
and current deliverables plus one useful rollback outside
target directories. After checking source and artifacts, delete owned compiler
intermediates and scratch outputs. Keep small logs, hashes, first failures,
and actual available-space observations. Preserve shared caches, held work,
user data, keys and installed services.

## Remote on linked devices

Choose **Remote** in More or Settings. The opt-in
[native Remote build](native-remote/README.md) adds direct Connect sessions
to the personal device list on iPhone, iPad and Mac Catalyst. The Mac can
offer display sharing, input and system audio. This build requires signed
passkey support on both devices. A public web link and the optional gateway
are available under **Browser and gateway options**.

In the standard app on iPhone and iPad, **Open personal
Remote** presents the website in Safari Services. **Open in default browser**
is also available and is the primary action on Mac Catalyst. If your devices
are already linked in a Safari profile, choose **Copy link for Safari** and
paste the link into that profile. The in-app browser can have different site
data. On Apple TV, scan the QR code with a phone camera or type the address
on another device. The personal session runs on that other device.

All these actions use only [the public Remote link](https://bluefin.mov/#remote).
Unlock bluefin.mov with the same personal passkey on both devices, then
select a linked device in Remote. Use Connect in that browser profile to link
a missing device. The native library sign-in cannot grant desktop access.

**Use Moonlight Web** opens a separate gateway viewer, including on Apple TV.
Use your own paired gateway and an HTTPS Desktop link with the exact path
`/stream.html?hostId=1&appId=2` and your own IDs. The gateway cannot use
the bluefin.mov host. Review the address and mapping before connecting.
Apple TV requires gateway credentials, WebSocket transport and stereo audio.
The old `/remote.html` receiver has been retired.

Run `RemoteDestinationTests` and
`BluefinTests/testBrandedPasskeyQrUsesStandardAppleScannerAtDisplaySize` in
the iOS and tvOS host test targets. Check that opening Remote alone starts
no browser or gateway session, dismissing Safari returns to Remote, and
cancelling a gateway review or leaving the app requires a fresh review.
