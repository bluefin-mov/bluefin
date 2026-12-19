# Static Bluefin

Build from a clean checkout using the GPUI web prerequisites with Node.js 22 or later and Python 3.
The output includes a same-origin source download with the client build inputs.
Only tracked paths from the release checkout go in this archive. Check new files
are tracked before packaging. A source download can also be rebuilt without Git.

```sh
cd apps/bluefin-gpui
./build-web.sh /tmp/bluefin-static --static-site
node tests/static-browser.mjs /tmp/bluefin-static
node tests/graphics-backends.mjs /tmp/bluefin-static
node tests/startup-recovery.mjs /tmp/bluefin-static
node tests/tab-return.mjs /tmp/bluefin-static
```

The integration test requires Playwright and Chromium. It intercepts the official
origin locally and uses a virtual authenticator. No outside credentials are used.
The test rejects third-party traffic before unlock, exercises cancellation, creates a
passkey, renders the GPUI canvas, saves a preference, locks and reopens the
profile, and verifies rejection of tampered ciphertext. Set `BLUEFIN_TEST_WEBM`
to a disposable local WebM clip to check playback, dock the video, scroll Home
and tap the fixed toolbar. The preview must stay aligned with the floating
controls and keep the same paused decoder throughout the scroll.

The static player uses passkeys exclusively and has no dependency on Apple
signing or an Apple account. Packaging drops WebAssembly debug names and
producer metadata and verifies the compressed player. Compare the byte
counts of `bluefin.wasm.bin` and its decompressed module separately.
The source archive is only transferred when requested.
Set `BLUEFIN_GZIP` to an optional build-time executable that reads the
module on standard input and writes gzip to standard output. For example,
a wrapper can run `libdeflate-gzip -12 -c`. Packaging checks the decoded
bytes against the original module before writing the release.

## Incremental releases

Set `BLUEFIN_PREVIOUS_WASM` to the previous public build’s
`bluefin.wasm.bin` when building an update. The packager compares the
decompressed modules, emits a compressed patch when it saves at least
15%, and always ships the complete player for new installations and
recovery. Run `node tests/atomic-update.mjs <previous-site> <new-site>`
to check the upgrade, warm reload, and damaged patch fallback.

Publish the index, manifest and versioned assets together. The app checks
for a release when it becomes visible and every five minutes while open.
At the idle sign-in screen it refreshes automatically. An unlocked session
can choose **Update Bluefin** or **Later** without interrupting playback.
The next launch uses the current release.

## Rust and browser boundaries

Rust owns input, motion, layout and local media parsing. WebAssembly builds
reject unsafe Rust in the GPUI and universal application crates. This check
does not cover the internals of dependencies, browser engines or drivers.
Browser modules handle startup, passkeys, file handles, media integration
and device connections. HLS support is loaded on demand. The Rust parser
uses bounded reads of selected blobs and skips media payloads by offset.

Run the local parser tests with generated recordings and malformed files
using an FFmpeg build with libx264.

```sh
BLUEFIN_TEST_FFMPEG="$(command -v ffmpeg)" cargo test --locked --features render-tests --lib local_media:: -- --include-ignored
```

Choose **Add to Home Screen → Download desktop player** before unlocking or **Settings → Install & desktop**
in the player. The [portable preview](../desktop/README.md) contains one
copy of the web player and launchers for Windows x64, Linux x64 and macOS
on Intel and Apple silicon. Build it by setting `BLUEFIN_DESKTOP_DIR`
to the directory containing all three launchers. Builds without them point
to the official download page. The ZIP is only fetched when requested.

The portable edition serves the player on loopback with a separate encrypted
browser profile. It does not include the self-hosted library server. The
web app can report its current display mode, a browser installation event,
or a matching installed manifest where supported. It cannot detect arbitrary
downloads, installations in another browser or copies on disk.

The entry screen supports an install prompt when the browser provides one.
On iPhone and iPad, Add to Home Screen explains the Safari Share action.
The favicon, inline mark and maskable PNGs share a vector outline. The page
sets the fin color alongside the background during startup and recovery.
Home-screen caches can keep the icon selected at installation.
The browser follows changes to the system motion preference during a session.
Rendering follows the browser’s animation callbacks. A visible canvas keeps
the same device-pixel density during a gesture and at rest, subject to the
device’s texture limits. GPUI prefers wgpu’s WebGPU backend in a secure
context. It uses the browser’s preferred canvas format and power policy,
with one storage buffer per shader stage and no optional device features.
A rejected device request gets one fresh adapter with standard resolution
limits. Bluefin validates the pipelines before attaching the window.
A lost WebGPU device can be recreated on the same canvas with a fresh atlas.

If WebGPU is unavailable, marked as software, or fails initialization, Bluefin
tries WebGL 2 independently. It checks the browser’s performance caveat and
wgpu’s software adapter classification. The final fallback is a Rust Canvas 2D
renderer with cached glyph masks and images. The browser decides how to
accelerate that canvas. No adapter information is persisted or sent.

WebGPU and WebGL 2 use the same lens shader on the region under each
floating control group. Render-only WebGL surfaces need an intermediate
GPU texture while glass is visible. WebGPU can copy directly from the canvas.
The graphics test uses a Chromium software adapter with controlled responses
to exercise glass, startup, recovery and rotation. For hardware verification, check
queue submissions and the adapter fallback flag on a real device.

## Live TV

Choose **Explore** for broadcaster regions and category rows, or **Expand**
for a full-height guide. The suggested country comes first. **All channels**
includes the other regions. Directory and category totals count distinct
feeds before availability checks. The guide count reflects channels ready
to view. Scroll down for more, swipe across the schedule to browse time,
and tap **Now** to return without changing stations.

Opening Live TV contacts the public directory and broadcasters directly.
Bluefin checks up to four public streams at a time, following short HLS
playlist chains and checking a small media prefix. It tries other published
renditions of the same feed when available. A station can still go offline,
use an unsupported codec, or restrict playback. Use Refresh to check again.
Connected tuners retain their server's access controls and are not opened
in the background. Guide data and captions depend on the broadcaster.

Under **Explore → Options**, review and apply optional checks for HTTP
listings, requested referring sites and player-specific listings. They
start off. Each option covers its entire category. Bluefin only attempts
HTTPS with its ordinary client identity. Hosts may see the viewer’s IP
address and browser details. These options never send fabricated headers,
downgrade transport or bypass the directory removal list.

TV fills the available viewport. Tap to reveal or hide the controls.
Playback controls fade while you watch. For videos with a duration, use
the timeline or skip ten seconds in either direction. When the first
video frame arrives, Bluefin loads the matching interactive room. The
fixed view plays while the room loads and remains available on failure.
Choose **Cancel 3D** to keep the fixed view. **Rooms** retries the room.

Drag the picture to look around without revealing the controls. Pinch
or scroll to zoom. Tap once to show the controls and again to hide them.
Choose **Center** to face the screen. Open **Rooms** to change the set.

**Automatic** opens TV episodes and live channels in **Den**, and
movies in **Penthouse**. The video determines the screen dimensions.
Changing quality or picture shape keeps the selected room. In Penthouse,
**View → City view** turns toward the windows. The Sun, lunar phase and
bright stars follow New York time and date, wherever you are. The sky
uses the device clock without requesting your location.

In **Theater**, the curtains open to the picture edges. The house
lights dim in stages while the aisle markers stay lit. With **Auto dim**
on, the aisle and room lights rise gently at the start of the credits.
Bluefin uses an end-credits marker when present. For unmarked movies
and episodes of at least ten minutes it estimates the start from the
running time. Live channels skip these cues. At the end, the house
lights rise fully and the curtains close over about five seconds.
Seeking back or replaying reverses the cues. Reduced motion skips the
animation.

Tap or pull down on the top left arrow to minimize. **Native** opens
the system player. The
inset rectangle beside AirPlay requests Picture in Picture. The four
corners beside Play toggle full screen with the Bluefin TV.
Browser support for these presentation modes varies.

In Music, swipe across the artwork in Now Playing to cycle through six
receivers and back to the cover. The same song continues. The record
sleeve uses the available cover, with an abstract print for missing art.
The left knob adjusts volume where supported. Turn **Seek** to move
through the song. The mini player keeps its standard layout.

Choose **Room** on a receiver or **Karaoke room** for a song with timed
lyrics in Sing. Under **View**, **Walk around** enables movement with the
arrow keys or WASD. On touch screens drag one finger to look around and
two fingers to move. Choose **Sit down** to return to the same room and
pinch to zoom. **Rear** turns the cabinet.

**View → 2D room** switches to a portrait or landscape render of the
same set. Swipe horizontally to switch TVs or open **TV style** to adjust
the picture. Tap **Rooms** to look around again. The same
media element keeps playing. Browser Back leaves an explicitly opened
room and returns to the previous player.

The browser uses the shared WebGPU device when available, with a WebGL2
fallback. **Enter VR** and **View in AR** require WebXR support and frames
the browser can put on a texture. Some streams require the browser's own
video surface. The AR view places the cabinet in front of you.

**Lighting** adjusts the room lights and color. **Auto dim** lowers
the house lights for playback and restores them on pause. A separate
slider sets picture lighting for this TV during the session. **Video LEDs**
follows the picture edges on flat panels, including the strip on the
console below the Penthouse TV and the side coves. **Tube glow** adjusts
the light cast by the curved glass and the softer spill behind the set. **Screen bounce** adjusts the light reflected
from the theater screen. The controls affect the virtual rooms only.

The GPU averages the light from small regions along each edge and
six larger areas across the picture. It smooths changes between frames.
On flat panels, light from neighboring LED zones overlaps as it spreads
from the TV wall to the slats, sidewalls and ceiling. A translucent
diffuser blends adjacent colors along the console and ceiling strips.
The city lights follow local time independently of the room dimmer.
If the browser only allows display of a stream, Bluefin uses its native
video surface and a compositor filter where available. Some effects,
including a mirrored picture in the projector lens, need a readable
video texture.

### Watch together

Open the same title on each device. In **Room**, choose **Together**
and **Host room**. Copy the code and share it privately with up to four
guests. On each guest device, open **Together**, paste the code and
choose **Join**. The host controls playback. Guests can walk around,
change cabinets and adjust lighting. Use **Mic off** to start talking
and **Mic on** to stop. Use **Together** and **Leave** to disconnect.
Leaving the 3D view ends participation. The room closes with the host.

Anyone with the code and matching media can enter while the host stays
connected. Bluefin Connect uses temporary identities and encrypted relay
connections. A room grants no library or device permissions. Each viewer
plays their own authorized source. A salted title and rounded runtime
comparison catches accidental mismatches but cannot distinguish editions
with identical metadata. Timing depends on the network and media timeline.
Non-seekable broadcasts can differ in delay. The host receives and relays
positions, room actions and enabled voice audio. Bluefin does not record
conversations. Only enable voice with people you trust.

To test with two fresh Chromium profiles and generated media, install
Playwright and FFmpeg and run `node tests/watch-together.mjs /tmp/bluefin-static`.
The check uses a simulated microphone and contacts the configured relays.

Live TV and videos start with closed captions off. Use **CC** or the
native player’s track menu to change the setting. Bluefin remembers the
on/off choice in the current profile. CC becomes available when the
broadcaster supplies a selectable track. Text printed into the actual
picture by a broadcaster cannot be switched off.

## Screen edges and full screen

On touch Safari the document has a single scroll snap position so WebKit can
show the page behind its translucent bars. The canvas keeps a stable backing
size while the usable control area follows viewport and safe-area changes.
The Home artwork can extend behind the status area. The header and tabs
stay inside it. Installed web apps use the standalone viewport.

Video rooms extend behind Safari’s floating bars. The controls stay
inside the visible area. Starting video by touch also requests browser
fullscreen when the browser permits it. Tap the four corners beside Play.
**Full screen TV** brings the TV forward and keeps its proportions.
Tap again to return.

On iPhones with video-only fullscreen, **Full screen room** shows the
rendered room in the system player. Bluefin sends frames locally from
the room canvas and keeps audio on the original video. Nothing is recorded
or uploaded. Swipe down to return to the interactive controls, seek or
look around. Use **View → Fill with TV** to enlarge the TV in the page.
If the video or captions need their own display layer, Bluefin keeps
the room in the page. **Native** always opens the original video.

On browsers that expose the Fullscreen API, choose **Full screen** in
**More**. This action includes native video and dialogs in the same
document. In iPhone Safari, use **Share → Add to Home Screen** and enable
**Open as Web App** to launch without Safari’s toolbar.

## Opening a profile

On a restored tab, the Bluefin mark stays visible until the stylesheet and
passkey controls are ready. If the old release has expired, the visible
tab retries once when online. **Reopen Bluefin** returns to the current
release if that retry fails. You may need to unlock your profile again.

After unlocking the profile, the browser checks the size and SHA-256
digest of a downloaded player or patch. Patched modules have a separate
digest check before compilation. Cache Storage holds one verified player
and a separate set of public room assets keyed by name and verified by
content digest. Every cache read is checked. No profiles, credentials or
media enter these caches. Storage is optional.

The download meter counts received bytes. After 12 seconds without data the
app retries once. Streaming compilation can fall back to buffered compilation
before starting the app. Once started, the site waits for the GPUI canvas
and keyboard input. A failed download can be retried in place. After a failed
initialization, reload to get a fresh WebAssembly instance. Keep site data
intact to retain the enrolled profile and library grants.

The recovery test exercises a stalled response, an unavailable cache, damaged
assets, stalled compilation, an unresponsive runtime, and preference recovery.
Run `node tests/tab-return.mjs <site>` and repeat with `webkit` as the last
argument to check missing styles and modules, retired builds, navigation
restoration and missing pages under the packaged content security policy.

## Browse, availability and requests

Home starts with recent activity and playable library titles. Explore shelves
open the full paged catalogs for each medium. On unlock, Home shows an initial
selection and requests current public topics and visible covers from enabled
sources. Wikimedia and Apple can see the network address of these requests.
The queries use public categories and storefront region, never library titles
or playback history. Disable unwanted sources in Settings. New picks rotates
topics. A failed refresh keeps the previous results in place.

Explore browses public titles. My Library limits results to personal sources
and followed podcasts. A film’s studio or a series’ original network is a
browsing category. Open the title to check its current regional availability.

Movies, TV Shows, Music and Podcasts load one page of public titles at a
time from Wikipedia. Books and Audiobooks include store listings alongside
the Internet Archive and playable or readable editions. Choosing a tab or
a topic sends a fixed catalog query. Private filenames and server labels
stay out of those queries. Public libraries can be disabled by source under
**Settings → Sources → Public libraries and live TV**. Select a content
country there to override the suggested market. When no country is saved,
the hosted site asks its own edge for a two-letter country code as public
browsing starts. The browser locale is the fallback. A country preference does not
grant access or bypass territorial restrictions.

Open a title to check provider listings and comparison pages. An exact
listing can be unavailable in the viewer’s region. A link marked Search
opens a provider query. Only current, matching offers carry verified access
types or prices. Choose Compare countries on a supported title to check additional
markets without changing the saved preference. The panel keeps the last
eight results until the title closes.
A connected library can supply regional offers and request options.
Independent catalogs have gaps and change over time.

A library administrator can set up Seerr on desktop or the server-hosted
dashboard under **Settings → Sources → Search & requests → Set up Seerr**.
Configure any Radarr and Sonarr services separately in Seerr. Keep service
credentials on the owning server. The public site and paired clients use
that library's account grants. Select Request options on an eligible title,
choose any required seasons, review the request and confirm to submit.

Compatible browsers can save eligible publisher files and authorized files
from direct HTTPS library sessions. A download streams to the chosen file.
It needs a file picker and a source that permits the request. A paired
playback grant only authorizes playback.

## Search and listening

On a standalone profile, typing filters the device library. Return or the
labelled search control submits the term to the displayed public catalogs.
A movie or person can open a Wikipedia article summary, attributed to its
contributors under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The linked article identifies the source and the page image. Image rights
vary by file. The credit links use Wikidata statements. Results depend on
the English-language index and the available credits and artwork.

Only the connected library can authorize private playback or issue a Seerr
request. Public metadata has no such authority. The static browser can
play supported podcast episodes from public HTTPS enclosures. Followed shows are stored in the profile. The web client can
query gPodder when you explicitly search for publisher feeds in Podcasts.
It accepts supported RSS hosts and checks audio hosts before playback. Some
publishers limit browser access. Built-in shows also have reviewed snapshots.
Downloads require a supported file picker and permission from the publisher.

The profile stores up to 128 recent on-demand positions using item and
parent identifiers. Files chosen in the browser use a fingerprint of sampled
bytes for resume. The file handle only lasts for the session. Live streams
have no resume point. Video stays in the Bluefin player until the viewer
chooses a different presentation mode.

## Hosting

Upload the **contents** of the generated directory as Cloudflare Workers Static
Assets. Use the custom domain `bluefin.mov`. The domain and scheme are part of
the passkey identity. Local development is also allowed on localhost. Leave
the admin feature disabled. The static files can run alone. For the hosted
country hint, regional lookups and title artwork, deploy availability.mjs as an ES module
alongside the assets, with asset precedence and no secrets or bindings.
The handler accepts a country request, a movie or series ID for title artwork,
or that ID and a country for availability. Rust validates the TMDB response
as data. When artwork is available, Bluefin requests the matching title
logo and backdrop directly from the TMDB image service. Missing logos fall
back to the title in text. The page is never displayed or executed as HTML.
Preserve the headers file and the paths under assets. The media service worker
executes in the browser. It needs the root scope on a dedicated HTTPS origin.

Check the public response for the security headers and cache policy. Verify
the binary hash against the staged file. A static asset host must serve the
binary as opaque bytes, with no implicit gzip decoding. The client checks its
integrity and decompresses it locally before streaming it to WebAssembly.
The build rejects any file above the 25 MiB asset limit.

## Privacy and limits

- Bluefin requires a passkey and user verification. Browsers without
  WebAuthn cannot enter. Use **Use existing passkey** to select a passkey
  already in your manager. After registration, some providers require one
  more confirmation. Bluefin keeps the credential ID, public key when
  available, and a random salt so reloading can finish that same enrollment.
- Persistent profiles require WebAuthn PRF encryption. A provider without
  PRF can authorize a temporary session with a signed, user-verified
  assertion using a passkey enrolled here. Bluefin verifies the challenge,
  origin, relying party, flags and signature before offering this option.
  Settings and connections stay in memory. A temporary session cannot
  open or replace a saved profile. If your existing profile needs PRF,
  choose the original passkey and a compatible provider.
- There is no password sign-in, hosted account or recovery service.
  Save a recovery file before clearing site data. A lost passkey cannot
  be replaced by a recovery file.
- The origin holds the credential ID, random salt,
  nonce and AES-GCM ciphertext. A fresh HKDF-derived, non-exportable key is held in memory
  while unlocked. The profile does not protect against hostile scripts running
  in this origin or someone with access to the unlocked browser.
- Reload or choose Settings → Lock Bluefin to lock the profile again.
  This locks this browser tab. Connect device keys, library authorization,
  media grants and their storage follow the existing Connect protocol.
  A local passkey does not grant any access to a private library.
- There is no Bluefin tracking service. Hosting infrastructure receives file
  requests and network metadata. Opening Connect can contact configured
  relays. Enabling catalogs, searching or playing content can contact media
  providers and connected libraries. Their own policies apply.
- Public catalogs use the shared Rust validation rules and bounded browser
  requests. Cross-origin restrictions, supported codecs and territorial rules
  still apply. Filesystem indexing, DVR, transcoding, acquisition and other
  server functions require a connected host. The static build does not run a
  native server in the browser.

## Back up a browser profile

In Connect, open **Profile recovery** and choose **Save encrypted backup**.
Save the latest file somewhere private outside browser storage. Repeat after
changes. **Protect against automatic cleanup** requests persistent storage
where supported. Explicitly deleting site data still removes the local copy.

On the same origin in a browser with no profile, choose **Restore from backup**
and unlock the file with the original passkey and a provider supporting PRF.
The encrypted file includes settings, progress, the device identity and
settled library grants. Finish pending changes first. It contains no media.
The site, credential ID and random salt are visible in the file header.
Recovery stages both journals in a fresh namespace before publishing it.
Library servers still decide whether saved access is valid.

Use recovery only to replace a lost profile. Restoring the same identity
on two active devices can cause conflicts. To add a device, use an invitation.
If you lose a device, revoke its access at the library. Keep files private
and discard out-of-date backups, which can contain older sharing decisions.

## Checking the hosted app

After unlocking, open **bluefin Connect** from Home. Either browser can
tap the fin on **Invite a device**. Set the expiry before creating the
invitation. It defaults to 30 minutes and accepts 30 seconds through 24
hours. Each invitation can be claimed once. Use **Share private link**
on supported devices or copy the link for a trusted recipient. The
recipient opens Bluefin, unlocks their own profile, reviews the invitation
and chooses **Connect**. On supported phones choose AirDrop or Quick Share.
The system controls nearby discovery and recipient approval.

When libraries are connected, select **Device only** to link without offering
your libraries. **Share libraries** offers the libraries available when you
approve. Each host authorizes its own grant. Open Connect to review devices,
change outgoing shares or remove a link. Independent library permissions
remain under the control of their issuing library.

- **Short code**. Type or paste the eight characters on the other screen and
  select **Connect**. Keep Connect open and online on both devices. Only
  choose **They match** if the second set of characters matches on both
  screens. The short code locates a temporary iroh listener. Both approvals
  are required to deliver the invitation over that specific connection.
- **Image**. Use **Save QR** to download the PNG. Select **Open QR image or invitation file**
  on the other browser, choose the image, then select **Connect**. You can
  also drop or paste an image. The browser reads the image locally.
- **File**. Expand **Invitation link and longer code**, then choose **Save
  invitation file**. The recipient opens the text file in Connect and reviews
  the link before connecting. The file expires with the original invitation.
- **Private invitation**. Use **Copy link**, or expand **Invitation link and
  longer code** to select the link or copy the 26-character code. These and
  the QR image can authorize a link. Keep them out of logs, reports and
  public screenshots. Use **Stop sharing** to withdraw an open invitation.

A complete invitation can be saved while its issuer is offline. Unlock
the same profiles before expiry so the devices can exchange receipts.
After approval each new library session connects directly to its host.
A device link alone grants no library access. The encrypted Connect stores
belong to the browser profile. A synced passkey alone cannot recover a
different browser's private grants.

The [navigation inventory](../NAVIGATION.md) maps shared screens and actions.
Set `BLUEFIN_QA_ROOMS=1` to test touch panning, cancellation, pinch zoom,
recentering, room selection, playback continuity and receiver changes.
Run `node tests/media-matrix.mjs /tmp/bluefin-static` with Playwright and
Chromium for the opt-in publisher checks. This test contacts public services.
Schedule gaps, geographic restrictions, codecs and catalog ordering can
change independently of a release. Test the first program and the first
station separately if a channel currently has no listing.


### Two-browser pairing checks

Run `node tests/standalone-connect.mjs /tmp/bluefin-static` with Playwright
and zxing-wasm installed. Substitute `--live` for the directory to check
production with isolated profiles and virtual passkeys. Codes stay out of
test logs. Run each case independently.

| Flags | What the test exercises |
| --- | --- |
| `--short --type --continuous` | Type the eight characters without first reloading and confirm the match on both screens. |
| `--short --clipboard` | Use Chromium's in-memory clipboard on headless Linux. |
| `--short --decline` | Declining on either screen prevents linking. |
| `--image` | Download and decode the PNG, reject an invalid file, import the PNG and confirm. |
| `--manual` or `--paste` | Type the longer code or paste an invitation link. |
| `--resume` | Save the request, reopen the original profile and finish linking from Home. |
