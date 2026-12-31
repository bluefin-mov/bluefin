# Bluefin Android

Native phone, tablet and TV client candidate. See [Android implementation and remaining gates](../../docs/bluefin/android.md).

The Gradle application can run the original synthetic demo without JNI. Live operations require the packaged JNI library and Android support from the existing shared Rust core. Retained build and device results apply only to their frozen source snapshots. The mesh invitation adapter described below requires fresh JNI/APK and device qualification.

Generated output belongs in bounded build storage. Pass `-PbluefinBuildDir` and `-PbluefinJniDir`, and keep Gradle user/project caches outside the checkout. Do not put credentials or deployment settings into this tree.

See the [physical StrongBox journal checks](strongbox/README.md) for the isolated debug fixture, Keystore failure cases and two-device replacement procedure.

## Remote on linked devices

Open **More → Remote** or **Settings → Remote** and choose **Open Remote with
passkey**. Sign in at [bluefin.mov](https://bluefin.mov/#remote) with the owner's
synced personal passkey to access media on linked desktops through Bluefin
Connect. Library access alone cannot grant Remote access. There is no extra
Remote code or gateway setup.

Android opens a Custom Tab in this profile's default browser. The app sends
only the fixed public link and a null Custom Tabs session marker. The browser
handles sign-in and retains its own session. Use your own browser profile and
sign out there before sharing the device. Closing the tab returns to the Remote
menu. Cancelling sign-in must never start a gateway connection or reopen the tab.

On a phone or TV, verify that the first focused action opens the browser and
Back returns without relaunching. With no compatible default browser, verify
that the menu offers recovery and **Done** remains reachable. On a TV without
passkey support, open the same link on a phone or computer using your passkey.

### View a linked screen in Bluefin

Build the JNI library with the matching Android sources. The native action
requires Android 9 or later and `-PbluefinPasskeyRelyingPartyId=bluefin.mov`.
For distribution, verify the signed app's Digital Asset Links association
with that domain and a Credential Manager provider that returns the WebAuthn
PRF extension. Builds without that relying party retain the browser option.

Link both devices through Bluefin Connect, resume device connections and
start screen sharing on the host for this Android device. Open **Remote →
View a linked screen in Bluefin**, select the linked computer and verify the
same personal passkey used on the host. If the Mac chose to restore this
share, turn on **Connect to a saved Mac share** before selecting the Mac.
The viewer derives a verifier specific to this pair of devices and never
falls back to the regular proof. This Android viewer receives video
only. It offers no control or audio. Disconnect, leaving the viewer, losing
focus or the secure surface, pausing Connect or forgetting the peer stops
the call. Reconnecting requires a new selection and passkey assertion.

The non-exported viewer runs in the main app process. The isolated browser
menu passes no identity, URL or credentials. The viewer checks a fresh
challenge, the installed app signing origin, the relying party and user
verification before deriving the same scoped proof as the web vault. It
rechecks the protected journal revision and confirmed peer route after the
prompt. A missing PRF, provisional route, library session or gateway approval
cannot start a call. The shared Rust viewer verifies both peers and delivers
AVC directly to the secure MediaCodec surface. Frame credit follows the
matching frame-rendered callback. No proof is saved for a later call.

Host tests cover the shared derivation vector, rejection cases, journal
changes, cancellation and frame handling. On a matched signed package verify
the actual passkey prompt, first picture, disconnect, revocation during
connection and playback, foreground loss and fresh reconnect. Check a
different personal credential fails. Device decoding, timing and end-to-end
operation require separate qualification.

### Optional Moonlight Web gateway

On Android 9 or later, choose **Use Moonlight Web gateway** to open the
separate viewer. Use the full Desktop stream link from a Moonlight Web
gateway paired with your computer. Verify the address, host ID and app ID
before connecting. Only share material you may transmit.
**Disconnect** closes the local viewer. Sign out on the gateway and lock the
computer separately. Gateway credentials cannot authorize personal Remote.
The old `/remote.html` receiver remains retired.

For a phone or TV regression check, enter the reserved example address
`https://desk.home.example.org/stream.html?hostId=1&appId=2`. Review must show
the host and both IDs before any viewer opens. On TV, press Select a second
time without moving focus. The initial choice must be **Cancel** and the form
must return. Review again, move focus to **Connect** and press Back to cancel.
On a phone, background the app during review. Returning must require a fresh
review. These checks need no sign-in or live gateway.

## Run the shared GPUI view on Android and Android TV

Build [the GPUI web target](../bluefin-gpui/README.md#build-for-the-web) in a trusted output directory.
Include the generated `snippets/` tree and `../bluefin-universal/media-worker.js` for the
web build that imports the universal player. Supply the directory as an absolute path.
From this Android project, with the SDK and Gradle environment configured, run

```sh
gradle --project-cache-dir "$ANDROID_BUILD/cache" \
    -PbluefinBuildDir="$ANDROID_BUILD/output" -PbluefinJniDir="$BLUEFIN_JNI" \
    -PbluefinGpuiWebDir="$GPUI_DIST" :app:assembleDebug :app:testDebugUnitTest
```

The opt-in APK opens the same Rust GPUI canvas on a fresh phone or TV launch. Touch
and text input go to WebView. The D-pad moves selection, center activates it, Menu
switches navigation focus and Search opens search. Tap **Bluefin Connect** or
select it with the D-pad and press center to leave GPUI and open the native
pairing screen. This alone never issues a code or starts pairing. Done returns to
the same paused GPUI view unless the user signed in or selected native Sources. Back first
leaves fullscreen video, then sends Escape to GPUI. Press Back twice for native
browsing, private media and background audio. Choose **More → Bluefin GPUI**
to return. Incoming links, restored native screens and
an existing native audio session stay with Android. Omit `bluefinGpuiWebDir`
for the ordinary native-only launcher and APK assets.

The host needs an accelerated Android System WebView with ES modules, WebAssembly,
DOM storage and either WebGPU or WebGL2. The single-threaded GPUI target needs
no shared memory. Startup checks for GPUI's initialized canvas and keyboard
input after the graphics backend is ready. Missing WebView, renderer failure or
a 30-second foreground startup timeout returns to Android. Browser playback
depends on WebView's codec and HLS support.

The build copies only the entry page, module, WASM, font notices, media worker
and directly imported wasm-bindgen snippets. Build from trusted sources. Size,
path and format checks do not authenticate code. The host serves those assets
under `https://appassets.androidplatform.net/gpui/` by default. The default
host uses Android's public Rust bridge for reviewed book, sports and guide
requests. Alternatively, `bluefinPublicCatalogOrigin` may specify a
dedicated trusted public HTTPS service. It then supplies the document origin
and the exact anonymous `POST /Bluefin/Public/v1/read` endpoint. No library server
or invitation chooses the origin. The packaged worker is scoped to `/gpui/` and
cannot send upstream network requests. Private playback remains native.

The packaged top document sets `document.documentElement.dataset.bluefinAndroid`
to `'true'` before GPUI starts. The shared Connect action should dispatch
`window.dispatchEvent(new Event('bluefin-connect'))` during user activation.
Android transfers a dedicated [message port](https://developer.android.com/reference/android/webkit/WebView#postWebMessage(android.webkit.WebMessage,%20android.net.Uri))
only to the main frame at the exact build origin. Connect uses an empty signal.
Separate scoped messages handle public reads, cancellation, guest highlights
and validated YouTube destinations. Frames are blocked. No invitation, token,
account data or pairing result crosses the port.

After rebuilding the web target, rerun the same Gradle command to replace the
bundled assets. On phone and TV, check that Connect opens the same screen as
**More → Bluefin Connect**, Back returns to native browsing and reopening GPUI
still works. With an older bundle that lacks the event, press Back twice and
use the native Connect action.

GPUI starts with the native public source switches, content country and reviewed
title removals. Subsequent GPUI choices stay in WebView storage until those
native settings change. There is no JavaScript bridge to account data, private
files or native settings. Only deliberate publisher links can open an external
app. Device testing is still required for rendering, IME, TV focus and playback.

## Play a local game

In **Games → Emulators**, select NES, Game Boy, Game Boy Color, Master System, Game Gear, SG-1000, PC Engine, CHIP-8 or Super-CHIP. The first game on each page runs in the app. In **Games → My games → Add game files**, choose a supported .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000, .pce, .ch8, .sc8, .sch8 or .bluefin-level file. Use files you have permission to play. The system picker passes up to 64 selections to this session. The shared player checks their contents. Choose **Add game source** for an HTTPS collection. Remembering the address and opting into automatic updates are separate actions on each device.

On the Android app, the D-pad steers a cartridge game. Press X for NES A, Y for NES B, Select for NES Select, A for Start, and B for the pause menu. You can also use the labeled buttons on the screen. See the [Games guide](../bluefin-gpui/GAMES.md) for supported cartridges, controls and the level format.

## Mesh invitation connection

Connect accepts an MC1 code or Bluefin invitation link, a photo, or an imported image/screenshot. Camera and image-picker actions depend on installed platform handlers; manual entry remains available on TV. The shared Rust decoder validates exactly one invitation before any connection starts. Captured photos use a private temporary provider and are removed after import or cancellation. Codes, passkey options and image bytes are excluded from saved-instance state.

The Rust native adapter returns after each journal transition. Android commits that transition with an encrypted, revision-checked Keystore journal before requesting the next step. Identity and request IDs are saved before Begin; the exact prepared Finish is saved before transmission and replayed after a lost response. Expiry can retire an attempt only before a Finish has been prepared. Cancellation reconciles an uncertain result and retains the device key until an issued session is revoked or a signup is denied. Passkey options travel through the pinned post-quantum mesh channel. Connect asks for the existing account password in the app only when enrolling its first passkey, then automatically opens Credential Manager and submits its response as the original device's signed Finish. No browser page or user-entered server URL participates. Cancellation retains the claim and does not reopen the system sheet until explicit Resume. Passwords are never written to the journal.

After Finish, the adapter verifies an ordinary authenticated library request before activating the tokenless mesh account. Native requests, artwork and playback retain the protected session, device key, server pin and application-approved relay policy. Sign-out keeps inactive cleanup authority until local resource release and server revocation are acknowledged. Explicit legacy username/password and QuickConnect compatibility remain separate account paths; a pending mesh attempt must be resumed or disconnected first. Library passkey actions stay in native mesh Connect. Personal Remote uses the browser's separate sign-in.

Regression sources cover Rust transition policy, exact Finish replay, CAS conflicts, encrypted custody, account activation, playback owner separation and actual Android storage/JNI limits. These sources are not execution evidence. Qualification still requires all three JNI ABIs, the final APK, camera/import/manual and native passkey cancellation/return, process death, approval, expiry, sign-out, authenticated media and real relay recovery on the supported device route. Existing optical and platform acceptance failures remain open.

## Native passkey identity

The package supplies `-PbluefinPasskeyRelyingPartyId` as the
`bluefin_passkey_relying_party_id` resource. Credential Manager uses this fixed
Bluefin identity; it never adopts a relying party from a typed address. The
server's native profile must match and approve the actual app signing-certificate
origin, and the identity domain must publish matching Digital Asset Links.
A missing packaged identity or unsupported OS fails before Begin. Android 9 or
later and a working passkey provider are required. An unsupported device reports
the system failure without silently opening a browser.

The provider sets the Android origin. Bluefin does not impersonate a web origin.
Rust derives the expected user handle from the protected journal's pinned NAS
and account binding. Registration must use that handle, and native assertions
must return it before the response is sent. The server still verifies the challenge, relying party, signature, user
verification, device claim and account policy. See the official
[Credential Manager prerequisites](https://developer.android.com/identity/credential-manager/prerequisites)
and [native passkey sign-in guide](https://developer.android.com/identity/passkeys/sign-in-with-passkeys).


## Free libraries on Android and Android TV

Home, Movies and Music expose the portable reviewed catalog without requiring an account. Libraries & sources is available from More and Settings. Its master switch and individual source preferences persist independently of account state. The content country is an explicit choice shared with the existing catalog display preference; no locale is silently accepted as public-domain eligibility. Defaults never overwrite an explicit off preference.

The thin Kotlin adapter calls freeLibrarySources, freeLibraryBrowse and freeLibraryPlan through the shared Rust JNI bridge. Its request path never adds account fields, cache roots, pinned routes or authorization headers. Book rows expand every provider-supplied chapter through the parent identity; page bounds, source identities, license/action fields and trusted media destinations are checked before UI or playback. Provider-page-only records do not expose a Play button. Download is an explicit verified URL handoff to an installed handler, not a claim that the app has completed an offline download.

An explicit FreeLibraryPlayback value selects public media; a matching private LibraryItem identifier cannot select that route. Public video uses the foreground Media3 player; public audio uses a separately admitted media-service queue. Both replace the prior reader and do not emit private watch reports or library cleanup calls. Master/source/country changes and account changes retire the current reader. A unique playback occurrence prevents a late completion from dismissing a replacement. The library and chapter UI stay mounted below the full-screen player so Back returns to the same details. Public audio continues in the background service; public video closes when the app leaves the foreground. The authenticated playback and reporting path remains separate.

FreeLibrariesTest contains twenty focused boundary, country, chapter, identity, capability, removal and cancellation regressions. The JNI module adds two tests proving strict anonymous source operations do not wait for account admission and disabled plans fail before routing. Run these through the project’s qualified Android Gradle/JNI lane; source review alone does not establish Kotlin compilation, APK execution or device playback.

### Public audio and selected local files

Free-library music and audiobooks use the existing foreground media service. Selecting
a whole audiobook gathers its bounded chapter metadata and requests a fresh Rust
playback plan for each chapter as it becomes current; it does not prefetch the
recording. Playback continues when returning to the library. Current playback can
be reopened or stopped from the library bar and standard media controls. Source,
country, removal, and account changes revoke the admitted queue. Public playback
does not send private-library reports or inherit account headers.

Libraries & sources includes per-title removal, restore, and a button to remove the
four original sample titles. Explicit choices persist independently of sign-in.
The system document picker opens only the chosen audio/video file; this local-file
player closes when backgrounded. It does not scan device media or upload the file.

The Android source recovery includes five new focused queue/removal tests and
three recovered native instrumentation cases for the actual JNI registry, settings
recreation and first/next-chapter progress with source revocation. These tests and
native Media3 playback still require execution through the qualified
Android build/device route; source review is not a playback result.

### Sources added on this device

Add source validates a canonical RSS, OPDS, PeerTube or public JSON catalog
descriptor through the shared Rust core. The descriptor is saved only on this
device. Each custom source has its own persisted switch and Remove source action.
Website and YouTube entries open the original service; no stream extraction or
provider account is implied. OPDS navigation and paging preserve the core's
opaque catalog cursor. Playback and reading re-fetch the exact item identity from
that page instead of trusting a caller-supplied stream URL.

Plain-text and PDF books with an explicit read action open in the native reader
after a fresh Rust plan. Selected book files are bounded to 8 MiB; text is bounded
to two million characters and PDFs render one page at a time. Temporary PDF files
are removed after rendering. Unsupported formats and publisher borrowing/payment
links open at the original source. Source opt-out cancels active JNI requests
through the independent native cancellation operation and closes the reader.

ExternalSourcesTest adds eight authored adapter cases, including a cancellation
signal delivered while the synchronous original call is still blocked. One JNI
case checks anonymous custom-source inspection. Build, device execution and
external publisher playback/reading remain separate qualification requirements.

### Appearance and window orientation

The application and native Media3 controls use navy #071828, silver #A2ACB0 and
periwinkle #8088A5. Navy and silver exchange foreground/background roles with
system appearance; selection and the current timeline marker use periwinkle.
Media content and caption accessibility settings retain their own presentation.

The actual app window selects its navigation: landscape uses the television rail,
spacing and focus experience; portrait uses the phone navigation bar, including
on tablets. Orientation and window-size changes recompose without recreating the
Activity, preserving selected details and playback ownership. The existing
passkey-specific night-mode ownership behavior remains in place.

BluefinAppearanceTest contains five authored contract tests. NativeAdaptiveLayoutTest
captures the real navigation and screenshots at two rotations and a return,
checks Activity ownership, and writes an unscored review.json next to the images
in the disposable device's qualification/orientation directory. It requires the
bluefinDisposableDevice instrumentation argument. Actual screenshot inspection
and ratings must be recorded separately; an authored test is not a visual pass.

## Public Sports before connecting a library

Sports opens real public scoreboards, exact game details, team statistics,
play-by-play, standings and team following before sign-in. It uses the existing
shared Rust ESPN adapter for all seven released leagues. Android does not fetch
or normalize a second provider API. Scores and provider broadcast labels confer
no media playback authority; connected library channels remain explicit library
selections.

Scores supports previous/next day, Today, an explicit valid date, and a filter
for teams followed on this device. Following retains the provider, league and
numeric team identity; it persists separately from account state and does not
write server preferences. Missing ranks are not inferred from row order.
Scheduled games may legitimately have no statistics or plays. An unavailable
feed has an explicit retry state and is never converted into an empty day.

The anonymous native request has no server, token, account, route or headers.
JNI removes only its own Android platform decoration before forwarding the four
exact public sports operations to the strict shared contract. Unknown fields
still fail there. Fetches have the Rust adapter's existing six-second deadline
and 2 MiB body cap. Account changes, a retired screen, tab/league/date changes,
and backgrounding fence late replies. Refresh retains visible data for the same
selection while a replacement request is running.

PublicSportsTest contains ten authored contract, identity, failure, bounds,
following and retirement cases. One Rust JNI case covers strict anonymous
dispatch and rejection before network work. NativePublicSportsTest contains two
separate actual provider/device cases: positive games/details/teams/standings
through packaged JNI, and the ordinary unconnected UI with persisted following.
The device cases require an admitted disposable installation with
bluefinDisposableDevice=true and bluefinPublicSportsNetwork=true. They write
public-data receipts, actual accessibility nodes and screenshots, including on
failure, under the app's sports-acceptance output directory. Receipt fields bind
bluefinSourceCommit and bluefinNativeCoreSha256 when supplied by qualification.
These test sources are not a claim of APK execution or successful device
acceptance.

## Standalone Bluefin Connect

The header's approved fin opens a one-use device code without a server account.
Connect also accepts an app link, a code, a system-camera photograph or a selected
QR image. Library account invitations remain in their own confirmation/passkey
flow. A standalone device link records a pinned peer identity and grants no media
or account access.

The adapter uses the shared bluefin/device-link/2 protocol. A 32-hex request ID is
committed before issuance; an uncertain reply retains that ID. Preparing a claim,
saving its provisional peer, confirming the host's durable receipt, promoting
the local peer, and acknowledging it are separate protected transitions. Atomic
Retire catches a confirmation racing a close; the exact peer is saved before
Retire(savedPeer) permits release. Typed missing-host results recover an expired
process, while network/storage errors preserve the pending journal. Incoming
expiry requires an explicit clear unless both peers were already confirmed.

A separate device-links-v1 Android Keystore key, AEAD domain, app-private journal
and revision-checked fsynced commit keep this identity independent of account
sign-out. Seeds and invitations are not written to saved instance state, playback
Intents, public-media requests or logs; incoming app links are consumed and
removed from the Activity Intent. An app-owned bounded observer settles a late receipt
after the screen closes. The screen independently hides expired QR images.
Reopening, rotating or changing appearance never creates a replacement; a fresh
code requires another explicit logo tap. The PNG logos are unchanged copies of
the approved light and dark native assets. QR generation uses the shared fin
renderer without recoloring, cropping or a second QR implementation.

DeviceLinkStateTest and DeviceLinkCoordinatorTest contain 21 authored tests for
protected custody, stale/failed commits, phase ordering, lost replies, race
closure, expiry and authority rejection. The JNI test checks cleanup admission
and rejects private account fields. NativeDeviceLinksTest exercises actual
packaged JNI, generated fin-image decode, protected Android journals, competing
ephemeral local peers and durable receipt retirement. It requires
bluefinDisposableDevice=true, bluefinDeviceLinkFixture=true, a 40-hex
bluefinSourceCommit and a 64-hex bluefinNativeCoreSha256. It does not use a real
account, a physical peer or public relays. No test source is an execution result.
Actual cross-device relay/camera acceptance and explicit peer media sharing
require their own source-bound product walkthroughs.

## Dedicated Search and Browse

Opening Search shows Welcome to Bluefin, the search field and the Explore cards.
Each Movies, TV Shows, Music or Sports card opens its existing working category;
the approved fin opens standalone Connect through the same explicit tap event as
the header. Search submission, account refinements and result details retain their
existing routes. The empty Search landing does not show a misleading empty result
message. Media Home keeps its current shelves and layout. Landscape uses the
television card arrangement and focus; portrait uses the phone arrangement.

The durable Android acceptance workflow must inspect this real page in both
orientations, scroll through all four cards, open each destination, return to
Search, submit a real catalog query and compare Home before and after. This
source change has no recorded device or visual result yet.

## Explicit local song sharing

Connect on Android phones and Android TV can share selected, independently imported audio files with several linked Bluefin devices at once. Each grant names one recipient and one file. The system audio picker supplies the original file; Android checks that the selected container has playable audio tracks and no DRM metadata before the existing Rust owned-audio catalog hashes and imports it. This catalog lives in private, non-backed-up storage outside all account caches. It does not index the whole device or promote received peer bytes.

Select a linked device and an imported song, then confirm Share song. Each native grant lasts up to ten minutes while Bluefin remains available; up to 64 grants can coexist. The panel lists every share with its own Copy song code, Send code and Stop sharing actions. Removing an import revokes all of its grants. Removing a peer fences this installation's grants and readers for that peer while preserving other peers. If cleanup fails, the resource and protected peer remain available for retry. An unfinished pairing request does not prevent sharing or playback with previously linked devices.

A receiver reviews an existing BFM1 song code and explicitly starts playback. The pinned issuer must already be in its protected device registry. Media3 requests at most 60 KiB per native range, with no HTTP fallback, account credentials, private watch reports, file cache, or re-sharing route. Seeking retains the same occurrence/handle. Stop, backgrounding, an account transition, or forgetting the issuer invalidates the occurrence and closes its reader; stale closes cannot affect a replacement.

The Android adapter uses the existing shared ownedLibrary and peerMedia operations. No new sharing protocol or dependency is introduced. A device link itself does not grant media or transitive library access.

Acceptance sources cover metadata and range bounds, concurrent grants to several peers, targeted revocation, cleanup failure custody, and media during pairing. The JNI boundary tests reject account authority on both ordinary media and cleanup operations. NativePeerMusicTest requires an explicitly disposable signed-out installation, fresh source/core hash arguments, and bluefinPeerMusicFixture=true. It generates its own local peers and WAV, verifies actual Media3 progress, rejects a nonrecipient, and verifies revoked ranges fail. It writes native-peer-music-acceptance.json. JVM and shared-core tests do not establish packaged JNI, Compose, or physical-device playback; those require execution against the matched APK and native core.

## Device mesh files and notifications

Bluefin Connect exposes the shared installation-owned Blobs and Gossip runtime on Android phones and Android TV. It starts from the protected device identity independently of any library account. Confirmed pairing receipts can retain the exact peer's authenticated numeric routes; these routes survive restart, and the app's relay allowlist still controls relay use. A foreground observer reports network changes and refreshes state every ten seconds. Pause/resume intent, up to 64 paired identities, and up to 32 explicit notification groups live in the encrypted device journal, bounded to 256 KiB.

Each notification group has a name, a portable `BFG1-` topic code, and an explicit local roster of paired endpoints. Creating, joining, changing the roster, and leaving save local consent before applying it to the runtime. Pairing alone never joins a group or grants resource access. Incoming change hints appear in the device panel only for a saved group and its approved members. The panel refreshes native status and does not turn a notification into resource authority.

The file panel accepts explicitly selected files or text up to 32 KiB and issues a ten-minute grant to one chosen paired recipient. Several grants can remain active together, with separate copy and revoke actions. `BFB1-` uses standard Base64 of the shared native BlobShare JSON. A receiver reviews the pinned issuer and size, then explicitly receives verified 16 KiB ranges, up to the shared 4 MiB receive limit. Empty wire blobs still require an authenticated native proof. The received buffer can be saved through the system document picker or discarded; received bytes do not enter the owned-file sharing store. Devices without a system picker retain text sharing and the existing local-song streaming controls.

Peer removal fences that peer's grants and active transfers and removes it from saved group rosters. A late native range or cached result cannot publish bytes after its peer is removed or the mesh is paused. Other peers' grants remain active, and a waiting range does not hold the pairing coordinator. Runtime blob stores and grants are transient: process exit or mesh pause discards them, while protected identity and group consent remain available for restart. This bounded file lane does not claim to host a complete music library; larger music uses the existing imported-audio range service.

DeviceMeshProtocolsTest covers portable codes, protected-state migration, all 32 groups with 64 peers, encrypted journal bounds, consent-before-effect ordering, route/pin preservation, independent grants during pairing, member-filtered notifications, actual adapter cancellation while a native fetch is blocked, and zeroing of undeliverable buffers. Host JVM and JNI tests do not qualify APK packaging, Compose rendering, physical connectivity, or background execution. Those still require the matched package and installed-device lane.

## Public YouTube

Libraries & sources can save YouTube source links or open a video/playlist directly.
The shared Rust youtubePublicPrepare operation validates the identity; it does
not authorize playback. On explicit agreement the Android client calls shared
youtubePublicEligibility and accepts only a fresh, exact, complete checked
video sequence with explicit Made for Kids status. Up to 50 checked playlist
members are rendered in their returned order. No mutable remote playlist ID is
passed to the player. The documented official getVideoUrl callback identity is
checked on state/progress changes. A different content video retires the player
and requires a new eligibility check; unknown transient metadata is never a
positive playback observation. Channel links remain original-service handoffs.

The renderer is the installed OS WebView with YouTube's visible privacy-enhanced
IFrame player and official controls. It uses the actual installed package as the
HTTPS origin/Referer, disables autoplay, retains provider branding/ads, and exposes
provider errors and the canonical original page. Foreground progress is not
stored as watch history or analytics. Source/master changes, account retirement,
backgrounding and close stop the owned player. Landscape puts the full-size
player beside scrollable controls; portrait keeps the complete player above
the controls. The wrapper uses Bluefin's navy/silver palette.

Private package staging may supply -PbluefinPublicCatalogOrigin=<HTTPS origin>.
This generates R.string.bluefin_public_catalog_origin; the checked-in default
is empty. No signed-in server is used as a fallback. No provider key belongs in
the application. A missing origin or unavailable/unchecked provider metadata
remains an explicit failure with an original-page handoff.

YouTubeEmbedTest covers identity, freshness, exact checked playlists, unknown
fields, anonymous transport and stale-screen retirement. The JNI
public_youtube_contract_tests exercise shared operation routing and rejection
of private fields. NativeYouTubeTest requires the owner's disposable device,
matching source/core receipts, a configured eligibility service and actual
provider data. Flags are bluefinDisposableDevice=true,
bluefinYouTubeFixture=true, bluefinSourceCommit, and
bluefinNativeCoreSha256; optional bluefinYouTubeInput chooses a reviewed
public video/playlist. It records actual provider state, position, screenshots,
and failures under youtube-acceptance. Authoring these tests does not establish
runtime acceptance.

Provider/API references:
- https://developers.google.com/youtube/terms/required-minimum-functionality
- https://developers.google.com/youtube/terms/developer-policies
- https://developers.google.com/youtube/iframe_api_reference
- https://developers.google.com/youtube/player_parameters

## Music collapse and reopen

Service-owned public music, full audiobook queues and account/offline songs share an expanded Now Playing surface and a bottom mini-player. A downward touch drag anywhere on the expanded surface uses the same presentation action as the collapse arrow. Horizontal gestures continue to control seeking and volume; upward content scrolling does not collapse the player. The native media service retains its current queue and position when the expanded UI closes. Reopening attaches a controller to that existing service without issuing another playback request. Stop music is a separate action.

The same mini-player sits above compact navigation in portrait and at the bottom of the content pane in landscape. Public attribution remains visible in expanded playback. Peer recipient and system-picked foreground players retain their separate ownership and retirement rules.

The MusicCollapseDragTest cases cover direction, distance, reversal and cancellation. NativeMusicCollapseTest#downwardSwipeAndArrowRetainServiceQueueSeekAndVolume requires an explicitly owned disposable installation, current matched JNI, and bluefinMusicGestureFixture=true; it drives the real MainActivity and Media3 service with packaged synthetic audio, injects touch gestures, checks seeking/volume and retained playback, and saves screenshots plus node evidence under external files music-collapse-acceptance. Source inclusion alone is not a device acceptance result.

## Public YouTube source catalogs

Saved YouTube sources and the direct YouTube form accept canonical channel IDs, handles and playlists through the shared Rust source parser. The catalog adapter requests at most 20 checked records at a time from the deployment-configured anonymous service. It retains four pages in memory, preserves provider order and repeated playlist entries, and loads forward or earlier pages as the list scrolls. An opaque source-bound cursor is never a provider credential. Reloading an evicted page preserves its occurrence positions and later discovered pages despite opaque cursor renewal. Changed page lengths require an explicit refresh. Up to five empty provider pages are followed automatically before an explicit retry is required. Expired pages require a refresh; missing service configuration and provider failures remain explicit.

Selecting a catalog row performs a fresh official embedding and Made for Kids check before creating the existing OS WebView player. The user then explicitly starts the official player. Playlist playback retains the existing finite checked sequence; browsing supports larger playlists through pages. Source/master/account changes, backgrounding and closing the player preserve the existing retirement rules. There is no extracted stream, media download, provider API key, account header or stored watch history in the client.

YouTubeCatalogTest covers canonical source/page output, bounded provider order, opaque cursor renewal, unavailable states and anonymous authority. NativeYouTubeTest adds a real JNI source/authority check and the positive publicChannelCatalogAndSelectedVideoShowActualProviderPlayback fixture. The latter requires bluefinYouTubeCatalogFixture=true, a configured owned service with actual official provider credentials, and a matched-source disposable Android package. Its screenshots and JSON go to youtube-acceptance. A notConfigured result is evidence of an unmet prerequisite, not positive provider acceptance.


## Complete public catalogs and native resources

Android and Android TV consume the shared ten-source registry, preserving each explicit saved opt-out and the original sample identities. Catalog adapters accept the canonical dynamic IDs, per-item rights and country eligibility, the 32-item Gutenberg page, five-item Commons page, and complete Archive/LibriVox child pages. Browsing keeps four resident pages with bounded cursor markers, forward loading and earlier-range recovery. One unavailable provider leaves the other Home shelves usable.

Books and licensed images use the shared `freeLibraryResource` / `externalSourceResource` boundary. The request contains the exact source/item identity and current source switches, never a media URL or private account. The core freshly resolves the permitted plan and verifies the complete body. Android rechecks the response identity, SHA-256, byte count and representation, renders complete UTF-8 text, native PDF pages or bounded PNG/JPEG images, and closes the owned reader when its source, account or foreground lifecycle changes. Unsupported document/image formats retain explicit original-source or download actions.

Public M3U sources use the same saved-descriptor and exact-plan path. The Live TV screen also exposes the shared IPTV.org channel directory with an independent persisted switch, country/category search, bounded pages and current blocklist-aware ID resolution. Broadcaster rights and regional restrictions remain visible. A public channel requires an explicit public selection; a similarly named private library item cannot route into the anonymous player. No public playback sends private library watch reports. Changing a source or country retires the same foreground player.

The top-right More menu starts with Bluefin Connect. Connected Live TV channels are offered before free directory rows; the existing connected-library Home remains the primary catalog.

These are source contracts. Final acceptance requires the matching current JNI/APK and actual device execution; old scaffold JNI, parser tests or earlier package receipts do not establish runtime playback or visual quality.

Foreground mesh recovery observes Android default-route and link-property changes, including a Wi-Fi to cellular handover where both routes have internet access. It notifies the shared iroh pool immediately, checks the current protected connection every 15 seconds while healthy, and retries only native-classified transient failures with jitter and an 8-second maximum delay. Authorization, peer-identity, relay-policy and configuration refusals stop recovery for that account lifetime. Backgrounding cancels the recovery driver; the app resumes it on return without promising an unrestricted background connection. One bounded native health request may remain in flight, and its result cannot update a replaced account.

## Native display, sound and adaptive playback

Rebuild JNI together with the app because playback observation schema v2 needs the matching shared core.
Video admission intersects hardware decoder formats with the active display's enabled HDR types
(and the current display mode on API 34+). HDR10, HLG and HDR10+ stay native when observed.
Dolby Vision additionally requires an observed profile 5 or 8 decoder and rejects enhancement
layers or unknown profile-8 base compatibility. Verify the resulting signal on the actual
display and receiver.

Encoded surround requires the media usage's actual output route and a positive direct-format
query. On API 29–32, a bounded zero-volume silence probe identifies the routed device before
querying it. API 33+ uses the routing-policy API. AAC surround additionally requires a matching
LC decoder and a direct multichannel PCM path. Unknown routes keep the conservative stereo
fallback. JOC transport support does not by itself certify audible Dolby Atmos.

Media3 retains its native HLS adaptation and decoder fallback. A stalled direct library rendition
or a recoverable decoder/audio-route failure can request one measured-bandwidth compatibility
stream, retaining the selected source, tracks and absolute resume position. Authentication,
permission and DRM errors never trigger this retry. Capability reads run off the UI thread.

### Native Remote control and computer sound

The native screen picker offers separate **Request keyboard and mouse** and
**Request computer sound** choices. Both start off. The Mac host must grant each
service. The shared Rust Remote engine intersects those grants with the viewer's
request, and accepts control only after decoding a picture. Library access does
not grant either service. The previous view-only JNI entry remains available.

Tap and drag on the displayed screen sends a left-button pointer gesture.
A physical keyboard uses the shared bounded USB key subset. Physical mice can
move, scroll and send primary, secondary and middle buttons. Escape is delivered
to the remote application. Use **Disconnect** to end the session. Losing focus,
visibility, the surface or the linked-device permission ends the call and
releases its held input. A rejected or full native input queue revokes the call
instead of losing a key-release edge. No arbitrary duration limit is imposed.

Enable **Use gamepad as keyboard** together with keyboard and mouse control.
The Mac receives the same key events as it does from the Apple viewer. D-pad
and left stick map to arrows, A to Space, B to Escape, X and Y to those keys,
L1 and R1 to Q and E, and Start to Return. Center the stick once after joining
or refocusing. Releasing or unplugging one controller leaves keys held by
other controllers and keyboards pressed. All controllers share one keyboard.
This option sends discrete key events. Native analog precision, separate
player seats, triggers and rumble still require a game protocol.

Requested computer sound uses host-approved, 48 kHz stereo PCM. Playback has a
bounded submission queue and uses nonblocking AudioTrack writes. A slow decoder
or output device cannot make the worker wait for a full audio buffer. Timestamp
replay and malformed packets are rejected, and long gaps flush queued sound.
The viewer requests no microphone permission. It closes audio with the call.
Output timing, audible synchronization, hardware decoder behavior, touch/mouse
mapping, actual Bluetooth keyboards and controller hardware require physical
qualification. Virtual keyboard support and microphone transmission remain open.
