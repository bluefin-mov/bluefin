# Static Bluefin

Build from a clean checkout using the GPUI web prerequisites with Node.js 22 or later and Python 3.
The output includes a same-origin source download with the client build inputs.
Only tracked paths from the release checkout go in this archive. Check new files
are tracked before packaging. A source download can also be rebuilt without Git.

```sh
cd apps/bluefin-gpui
./build-web.sh /tmp/bluefin-static --static-site
node tests/static-browser.mjs /tmp/bluefin-static
node tests/connect-settings.mjs chromium
node tests/connect-settings.mjs webkit
node tests/browser-custody.mjs chromium /tmp/bluefin-static/assets/*
node tests/browser-custody.mjs webkit /tmp/bluefin-static/assets/*
node tests/graphics-backends.mjs /tmp/bluefin-static
node tests/startup-recovery.mjs /tmp/bluefin-static
node tests/tab-return.mjs /tmp/bluefin-static
node --test tests/library-cards.test.mjs tests/library-access.test.mjs tests/library-player.test.mjs
node tests/library-access-browser.mjs chromium /tmp/bluefin-static/assets/*
node tests/library-access-browser.mjs webkit /tmp/bluefin-static/assets/*
node tests/library-cards-browser.mjs chromium /tmp/bluefin-static/assets/*
node tests/library-cards-browser.mjs webkit /tmp/bluefin-static/assets/*
```

The integration test requires Playwright and Chromium. It intercepts the official
origin locally and uses a virtual authenticator. No outside credentials are used.
The test rejects third-party traffic before unlock, exercises cancellation, creates a
passkey, renders the GPUI canvas, saves a preference, locks and reopens the
profile, and verifies rejection of tampered ciphertext. Set `BLUEFIN_TEST_WEBM`
to a disposable local WebM clip to check playback, dock the video, scroll Home
and tap the fixed toolbar. The preview must stay aligned with the floating
controls and keep the same paused decoder throughout the scroll.

The browser custody check exercises the packaged `vault.js` in Chromium and
WebKit with credential providers disabled and all external requests blocked.
It verifies nonextractable installation and derived keys, purpose separation,
damaged settings rejection, namespace binding and stale writer rejection. It
also checks that restricted and temporary profiles expose only their intended
capabilities. These local browser checks do not establish native approval,
physical key custody, issuer withdrawal or production release qualification.

For the camera motion check on a Linux host with Vulkan and WebGPU, set
`BLUEFIN_TEST_ROOM_FRAMES=1` alongside `BLUEFIN_TEST_WEBM` for the static
browser test. Supply a disposable clip long enough to keep playing during
room setup and 5.6 seconds of zooming, for example 50 seconds at 6 fps.
This check uses a 390 × 844 canvas at device scale 1 and counts copies from
the video into GPU textures against presented video frame callbacks. It
allows two frames at the sampling boundaries. Keep the standard test for
high-density layout coverage.

The player offers temporary sessions and remembered browser links without
a passkey. Remember a link only in a private browser profile. Anyone with
that profile can reopen approved libraries after lock. Connect retains a
nonextractable installation wrapping key in IndexedDB and encrypts settings
and link records separately. Clearing site data loses the link. Withdraw
access on the approving device first. Same-origin code can still use these
keys. The remembered profile cannot grant another library, open personal
Remote, or export a recovery backup. A separate optional passkey profile
supports those personal features subject to the relevant server approvals.
Packaging drops WebAssembly debug names and
producer metadata and verifies the compressed player. Compare the byte
counts of `bluefin.wasm.bin` and its decompressed module separately.
The static release offers opaque Brotli and gzip files. A browser with
streaming Brotli support fetches the smaller representation, checks both
byte counts and authenticates the expanded module before compilation. Other
browsers fetch gzip directly. A rejected Brotli response falls back to checked
gzip. A matching patch or verified gzip recovery checkpoint takes priority.
Preparation progress excludes expanded bytes from the network speed calculation.
The supplemental file stays outside the portable desktop download.

A returning visitor can transfer ownership of the cached module into the warm
compiler worker. If the worker fails after taking that buffer, startup reopens
and verifies the cache before falling back to ordinary compilation. No profile
or library credentials enter this worker.

The source archive is only transferred when requested.
Set `BLUEFIN_GZIP` to an optional build-time executable that reads the
module on standard input and writes gzip to standard output. For example,
a wrapper can run `libdeflate-gzip -12 -c`. Packaging checks the decoded
bytes against the original module before writing the release.

## Connect checks

With Playwright and zxing-wasm installed, run these checks against a
packaged site. Each uses disposable passkey profiles and the configured
public relays. The nearby test substitutes the Bluetooth picker and
characteristic read, then performs a real short-code connection.

```sh
node tests/standalone-connect.mjs /tmp/bluefin-static --photo
node tests/standalone-connect.mjs /tmp/bluefin-static --image --screenshot
node tests/standalone-connect.mjs /tmp/bluefin-static --image --resume
node tests/standalone-connect.mjs /tmp/bluefin-static --image --restart-recipient --continuous --duration
node tests/standalone-connect.mjs /tmp/bluefin-static --short --decline
node tests/standalone-connect.mjs /tmp/bluefin-static --nearby
```

The restart check closes the issuer before the recipient accepts a first
24-hour invitation. The recipient must reach Home on reload and keep the
pending link while the issuer is away. To exercise an upgrade, pass the
older build as the site argument and set `BLUEFIN_UPGRADE_SITE` to the new
build. Both browsers reopen with the updated files and their original vaults.

For the three-browser check, configure the disposable server binary, its
checksum, media tools and test relay as described in the header of
`tests/static-mesh-handoff.mjs`. Run the following with a local static build.

```sh
BLUEFIN_TEST_FRIENDS=1 BLUEFIN_TEST_SHORT_WEB=1 node tests/static-mesh-handoff.mjs /tmp/bluefin-static
```

The test compares the browser review with the disposable host’s pending
request before approval. It checks the account, selected movie, requested byte
range and permissions across reloads. It uses a different passkey for each
browser and exercises direct playback after both issuers close. It also
changes the browser’s reported free space and checks the server’s encrypted
files. Only a friend whose device reports insufficient space should write a
copy to the server in automatic mode. A guest must leave that copy unchanged.

To test an interrupted older **Share libraries** invitation, use the previous
static build as the argument to the three-browser check and set
`BLUEFIN_TEST_FRIEND_UPGRADE` to the updated build directory. The test closes
both browsers when the sender has saved the device and the recipient is
still waiting. It verifies that both original profiles complete the link on
the new build and share the collection without a second code.

Use `BLUEFIN_TEST_INVITE_RESTORE=1` with the same fixture on Linux to reopen an
authenticated library while a 24-hour invitation is outstanding. The test
pauses its disposable server during reload and checks the progress meter,
retry action, media access, original invitation and unchanged grant count.
Closing Connect from Home must return to the library and play its movie.

A QR photo is read locally. The camera action uses the system photo
picker. The site never opens a camera stream. Browsers with Web Bluetooth
can read a three-digit or legacy public locator from a nearby Apple mobile
host after the user chooses the device. Both screens must still approve
the comparison. Keep the comparison open until both sides have accepted.
A suspended tab resumes saved work after it wakes.

## Incremental releases

Set `BLUEFIN_PREVIOUS_WASM` to the previous public build’s
`bluefin.wasm.bin` when building an update. The packager compares the
decompressed modules, emits a compressed patch when it saves at least
15%, and always ships the complete player for new installations and
recovery. To support skipped upgrades, set `BLUEFIN_EARLIER_WASM` to a
path-delimited list of earlier public binaries (eight bases total). Publish
the entire output, including the integrity-checked recovery blocks. Only an
interrupted transfer needs separate block requests.

Run `node tests/atomic-update.mjs <previous-site> <new-site>`
to check the upgrade, warm reload, and damaged patch fallback.

Publish the index, manifest and versioned assets together. The app checks on
return, reconnect and every five minutes while visible. It verifies the new
entry page before reloading. An idle sign-in screen refreshes automatically.
An idle saved profile on Home can also refresh after a minute away. This
locks the profile and may require another passkey check. Playback, temporary
sessions, enrollment and unfinished work keep their current build. **Later**
hides the prompt for this build until the next safe update.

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
device’s texture limits. GPUI requests hardware WebGPU in a secure context
using the browser’s preferred canvas format and power policy. The same
binding runs on the website, in packaged WebViews and in the portable
desktop player. If the browser has no hardware adapter at the default
feature level, Bluefin requests WebGPU compatibility mode. Both attempts
share a startup deadline. The UI and 3D media rooms share the device.

The normal WebGPU shader reads one vertex storage buffer. Restricted
adapters can read a texture instead, still using WebGPU. A rejected device
request gets one fresh adapter with standard resolution limits and texture
instances. Bluefin validates the pipelines before attaching the window.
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

## Public starter library review

This review covers only preloaded media on the hosted website. It does
not grant distribution rights to private libraries or guarantee clearance
in every territory. The web catalog filters reviewed records before
building shelves. A saved preference cannot opt a feed back into the
starter library. Recheck rights, terms, attribution and hosting before
adding another source.

- Films include [Big Buck Bunny](https://peach.blender.org/about/) and
  [Sintel](https://durian.blender.org/sharing/) under CC BY 3.0 and
  [Spring](https://studio.blender.org/projects/spring/pages/about/) under
  CC BY 4.0. Preserve the production credits, original work and license
  links. These licenses do not imply endorsement.
- Music includes credited [Kevin MacLeod tracks](https://incompetech.com/music/royalty-free/faq.html)
  marked CC BY 4.0. ccMixter listings open the publisher page only.
- The US catalog includes two [Library of Congress](https://www.loc.gov/free-to-use/public-domain-films-from-the-national-film-registry/)
  records, The Hitch-Hiker and The Great Train Robbery. The latter links
  out. [LibriVox](https://librivox.org/pages/public-domain/) recordings
  and [Project Gutenberg](https://www.gutenberg.org/policy/license.html)
  public domain texts are limited to the US catalog. Keep full notices in
  text copies. Use the mirror for reading and avoid fetching third-party
  [Gutenberg covers](https://www.gutenberg.org/policy/linking.html).
  A country selection cannot establish physical location or local rights.
  The global web release excludes the US-only book covers and poster
  even from its source download. Detail pages omit TMDB title artwork.
- [Tears of Steel](https://mango.blender.org/about/) is a credited
  Blender film under CC BY 3.0. Play the unmodified file from its host.
- The [Storybooks Canada](https://www.storybookscanada.ca/downloads/)
  selection pairs 29 English texts with corresponding narrations. Recheck
  each work against the [audio licenses](https://github.com/global-asp/gsn-audio#license).
  Text appears without illustrations. Keep the original source, contributors,
  edition details and CC BY 3.0 or 4.0 link in the reader and player.
- Science series include 25 ESO videos and 18 Hubblecast episodes. The ESO
  reports also appear as video podcasts. Preserve each work’s full credits
  and links under [ESO](https://www.eso.org/public/copyright/) and
  [ESA/Hubble](https://esahubble.org/copyright/) terms. Use unedited
  publisher files under CC BY 4.0. No endorsement or logo rights implied.
- [Hacker Public Radio](https://hackerpublicradio.org/about.html) supplies
  17 selected episodes. Its [feed](https://hackerpublicradio.org/hpr_mp3_rss.php)
  specifies CC BY-SA 4.0. Show the author, publisher and license. Check new
  episodes for exceptions. A public RSS address alone does not establish
  redistribution rights. [Directory distribution](https://podcasters.apple.com/support/5108-how-apple-podcasts-distributes-your-shows-to-listeners)
  can be disabled. External podcast searches require a separate click.
- [The Indie Beat](https://tv.theindiebeat.fm/) publishes endpoints for
  third-party players. Play from station hosts. The live stage can be off
  air. [RetroStrange](https://live.retrostrange.com/) offers embedding and
  is limited here to the US selection. Recheck before changing the playback
  model or monetizing these placements. No recording, redistribution, ad
  insertion or download grant is assumed. NASA, Europe by Satellite, DW,
  France 24, BBC, Radio Paradise and [SomaFM](https://somafm.com/legal/tos.html)
  open the stations’ websites.
- Exclude arbitrary IPTV-org and Radio Browser streams, old podcast snapshots,
  automatic Apple store listings and unreviewed Archive and DVIDS media.
  See [Archive rights](https://archivesupport.zendesk.com/hc/en-us/articles/360014759692-Rights),
  [EU terms](https://audiovisual.ec.europa.eu/en/conditions-of-use) and
  [DVIDS restrictions](https://www.dvidshub.net/about/copyright).
- Sports uses [OpenLigaDB](https://www.openligadb.de/en/license) under
  [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). The public
  response retains the original match records and cites the source.
  Do not fetch referenced logos. Volunteers supply the results and goal
  timelines, which can be incomplete or delayed. Use official league pages
  for other play logs and broadcast options. Exclude automated ESPN feeds
  under the [provider terms](https://disneytermsofuse.com/english/).
  No sports video rights are implied by data licenses.
- Review date was 2026-12-21. Recheck new or changed files. See per-work
  credits in [open-media.json](../assets/open-media.json) and [starter.rs](../src/starter.rs).
- Explicit catalog searches, external links, personal files and authorized
  connected services are separate from bundled media. The website does
  not include any household's service configuration.

## Live TV

Add more Live TV through a linked library. Its permissions and tuner determine
which stations, guide entries and recording controls are available.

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

Starting 3D video with Play or Resume requests document fullscreen during
the gesture, before the room loads. Reopening the mini player or selecting
a room also requests it. Browsers decide whether to accept the request.
On iPhone Safari, swipe up along the right edge of the room to shrink the
toolbar. The rest of the picture keeps the camera gestures.

On a phone, choose **View → Motion look** and allow motion access if asked.
The first reading establishes your viewing direction. Turn to look around,
drag to pan, pinch to zoom or twist two fingers to adjust the horizon.
Center clears the adjustment and recenters on the TV. Gravity supplies the
level in portrait and landscape. The room retains the last usable level
when the phone lies flat. Motion stays on this device and ends when you
switch it off or leave the room. This mode does not use the camera.

Use **View → Full screen room** to keep the room interactive on browsers
that support document fullscreen. Tap the TV to open the movie in the
device player, or use **Full screen** beside PiP for Bluefin controls.
**View → Fill with TV** changes the camera framing.

On iPhones with video-only fullscreen, **View → How to hide browser bars**
shows how to use Safari’s **Share → Add to Home Screen → Open as Web App**.
The original movie owns Picture in Picture. The room has no auxiliary video.

## Opening a profile

On a restored tab, the Bluefin mark stays visible until the stylesheet and
passkey controls are ready. If the old release has expired, the visible
tab retries once when online. **Reopen Bluefin** returns to the current
release if that retry fails. You may need to unlock your profile again.

The sign-in page loads its controller modules in parallel. On a visible
return visit it checks the size and SHA-256 digest of the local player.
For an exact match it can load public bindings and compile the cached
module in a temporary worker before the tap. A missing worker falls back
to normal compilation. Downloads and updates still wait for the tap.
Only a successful sign-in can instantiate the module or open the library.

Downloads and patches also require size and SHA-256 checks. Patched
modules have a separate digest check before compilation. Cache Storage holds one verified player
and a separate set of public room assets keyed by name and verified by
content digest. Every cache read is checked. No profiles, credentials or
media enter these caches. Storage is optional.

For a returning library, the passkey screen stays up until the first
verified Home rows arrive or the library returns an empty result. An open
device invitation can continue while Bluefin verifies a saved library.
The meter shows connection activity until a section count is available.
After six seconds, **Retry library connection** wakes a delayed restore.
**Browse public catalog** leaves the reconnect running in the background. The regular Home
renders the encrypted local snapshot after the library confirms access.
Remembered profiles can reuse up to 96 encrypted images of at most 160 KiB
each for one hour. Each image is bound to the account, connection, media ID
and image variant. Temporary connections skip this store. A miss or failed
decode uses the normal library request. Writes follow successful decoding
and run independently of display. These images stay out of profile backups.

The Home progress bar counts the three primary sections and recommendations,
including sections that returned no matches. The speed measures response
payloads on the active library connection, including artwork. No bandwidth
probe or extra library request is required.

The player meter counts completed bytes including recovered blocks. Speed
counts only new response chunks. After 12 seconds without data the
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

Home opens with the allowed starter items, device files and available
linked libraries. Manage the public selection and content country under
**Settings → Sources → Public libraries and live TV**. Country preferences
change the catalog and do not override a provider’s rights checks.

In **Settings → Sources → Request website**, save the HTTPS base address
of your own request service, including any path prefix. Use a service with
TMDB-based movie and TV pages. Select a matching title and open its request
link to sign in at the service. Bluefin stores the destination in the
profile. Do not put secrets in the address. For in-app requests, use
Connect to link a library configured with a compatible request service.
Run any external programs on a machine you control.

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
that library's account grants. Select Request from connected library on an eligible title,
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
The linked article identifies the contributors. The hosted search omits page
images and TMDB artwork. Credit links use Wikidata statements. Country-specific
comparison links go to the provider. Connected services may supply offers.

## Public library cards in the web player

Open **More → Sources → Library cards** or **Settings → Sources → Library cards**.
Add a service for each library you use. Search the US directory by branch, name,
city or ZIP, or choose another country and enter a library name. Choose the
service your library offers. For a website, use its public HTTPS homepage.
Do not paste a private login link, card number, password or PIN.

Search **Open Library** for public editions in the Internet Archive reader.
Choose **Library of Congress** for early films, music, scanned books and
newspapers. Search **Wellcome Collection** for public domain books. For
another library, add **IIIF digital edition** with a compatible public
domain manifest URL. **Save to My Library** keeps a title on its media shelf. Reopening
a saved Library of Congress item checks the original record. Leaving its
player saves the page or playback position. Zoom in to read a scan.

Bluefin opens compatible text and EPUB chapters in its book reader. Public
scans use the same reader, page turns, zoom, two-page layout and bookmarks.
Select a saved public edition on its media shelf to open it directly.
Eligible films, recordings and audiobooks use the regular Bluefin controls,
including pause, seek and the mini-player. A time-limited grant also expires
while docked. An opaque session handle links the reader or player to the
current tab. Closing the player or locking the profile releases the grant.
Kanopy and Internet Archive keep their hosted viewers and access checks.

Matched US libraries offer **More from this library** when other links are
known. On Palace, choose **Library card options** for published registration
links or **Browse catalog** to find books and availability. Use the title
link to complete a hold or checkout with Palace. Other services have specific
guidance and accept public title links. You can also use the following options.

- Import a Libby tag’s Titles spreadsheet and review the list before saving.
- Paste the official Kanopy embed code and choose **Open Kanopy player**.
  Kanopy controls authentication and ticket use.
- Select permitted Freegal downloads or BorrowBox MP3 transfers. Files stay
  on the device. Delete borrowed files when the loan ends.
- Browse compatible OPDS catalogs for samples and open access titles.
  The built-in reader supports plain text and text from unencrypted EPUBs.
  Audio and video support depends on the browser. For a synced OPDS loan,
  Bluefin rechecks availability and expiry before opening a direct file.

Sign in on the library or service website. It handles eligibility, borrowing,
renewals, returns, holds and protected playback. Saving a link does not sign
you in. Use **Track a loan, hold or pass** to enter a title and any deadline
in your local time. Library cards shows the time left and lets you update a
record after renewal. Calendar reminders omit the title and library. Calendar
copies are independent and need updating when a deadline changes.

For an **OPDS 2 bookshelf**, a library catalog or another digital service,
choose **Sync or import a bookshelf**. Supply a complete JSON shelf export or
a public catalog or authentication document URL on the saved origin. The
catalog must advertise an OPDS shelf, and the browser must allow credentialed
reads from this site. Check the preview before replacing imported items.
Use **Update dates when I open this service** for automatic read-only
updates of matching loans and holds. Review changes to the list with
**Refresh saved bookshelf**. Your own entries stay on the list.
No automatic requests go to a library on startup.

Active titles appear on their media shelves. Select one to manage it at its
source. Holds, pickups and elapsed deadlines remain in Library cards.
Removing a record here does not change a library account. Entries use the
current browser profile, including its encrypted backups. A temporary session
keeps them in memory. Remove saved services before sharing an unlocked profile.

The US directory uses the [IMLS FY 2024 survey](https://catalog.data.gov/dataset/public-libraries-survey-pls-fiscal-year-2024)
and selected [Palace catalog links](https://catalog.thepalaceproject.org/).
The directory downloads only when you search it. A listing cannot guarantee
current service or access. See the directory generator for update instructions.

## Connect and library settings

Use **Bluefin Connect** in the toolbar to link a device or open a library.
Choose **Connect settings** there, or open **Settings → Bluefin Connect** directly.

- **Access** separates links saved in this browser from device permissions on
  the open library. The library owner can review individual permissions and
  sharing defaults. A saved link alone does not confirm a live connection.
- **Activity** shows the reports the library supplies to its owner. Request
  counts include automatic checks. Playback covers up to 30 days.
- **Storage** shows browser copies and the current download destination.
  **Automatic** checks the current profile’s writable libraries before each
  download, favors existing media and available space, and uses encrypted
  browser storage when none qualifies. Previously chosen destinations stay
  selected. A shared catalog alone grants no storage. You can also open these
  controls from **Settings → Sources → Storage**.

## Personal files in the browser

Use **Settings → Sources → Add media from this device** for compatible audio,
video and UTF-8 plain text books up to 12 MiB for text. **Storage** shows
site usage and estimated quota, retention settings, the download destination
and local copy deletion. Files you add from your device stay local. By
default a supported unlocked profile saves an encrypted browser copy. Each file index and each 1 MiB block has its own
authenticated encryption. The key is scoped to the unlocked profile. A
user-selected external file is saved unencrypted. The browser can decline
persistence, enforce its own quota or clear data. Keep original files.
Browser copies do not follow a passkey to a different device. A closed
browser cannot guarantee unattended downloads or continuous hosting.

The profile stores up to 128 recent on-demand positions using item and
parent identifiers. Files chosen in the browser use a fingerprint of sampled
bytes for resume. The file handle only lasts for the session. Live streams
have no resume point. Video stays in the Bluefin player until the viewer
chooses a different presentation mode.

## Hosting

Upload the **contents** of the generated directory as Cloudflare Workers Static
Assets. Use the custom domain `bluefin.mov`. The domain and scheme are part of
the passkey identity. Local development is also allowed on localhost. Leave
the admin feature disabled. Serve both compressed player files as opaque static bytes.

Run `node tests/remote-passkey.mjs` to check real browser PRF outputs with a
disposable virtual authenticator. Test Remote from two clean profiles with `node tests/remote-static.mjs SITE`.
This test uses virtual authenticators and simulates the stable second PRF result
for a synchronized test passkey. The imported test credential may also need a
simulated first result if the browser test protocol omits its PRF secret. It uses real Connect device linking and
WebCodecs over the authenticated Connect stream. Run again with `--desktop` to check the separate gateway.
For manual testing use the same synced passkey in both profiles. Choose
**Remote** from **More** or **Settings**. Use **Link a device** if necessary,
then **View** on one device. Keep the other unlocked and visible. Confirm
that the Bluefin controls work before choosing a screen. A different
passkey must fail before any command or capture, even for a shared library.

For Workers Static Assets, deploy `scripts/bluefin-edge/player.mjs` as the
entry module with `site/availability.mjs` and `site/apple-music-token.mjs` under
their respective filenames. Keep the existing `SCORES` binding and bind assets as
`ASSETS`. Set `run_worker_first` to
`["/remote.html", "/catalog/apple-music/token", "/.well-known/apple-app-site-association"]`.
The first route serves the inert return link for old Remote bookmarks.
The second serves the MusicKit developer token only for configured origins.
The third requires the verified JSON binding `BLUEFIN_REMOTE_WEB_CREDENTIALS`
from [the two signed Remote apps](../../bluefin-apple/native-remote/README.md#signed-device-qualification).
Without it that path returns an uncached 404. Keep the file out of static assets,
retain the existing HTTPS policy and confirm both the origin and Apple CDN.
Check that a GET returns 200 without redirecting and run
`node tests/remote-static.mjs --live --receiver` on the published build.
Leave the new player paths out of Worker-first routing. Retain any old
version-specific routes while clients still use HTTP-encoded manifests.
Verify the downloaded bytes and expanded Wasm hash after deployment.
Versioned assets are immutable for a year. The root document and update
manifest revalidate. Preserve player verification and partial updates.

Use `site/availability.mjs` for the coarse country suggestion, approved
book editions and score rounds. The suggestion stays in the tab for 30 minutes.
Never cache location at the edge. The book handler checks Cloudflare's
request.cf.country before every delivery, including on portable clients.
Only US requests for allowlisted editions proceed. Missing or unknown
location fails closed. A tab preference, request header or saved desktop
link cannot override the server decision. Browser responses use no-store.
Only the fixed upstream resource can be cached separately.
No media proxy, profile, credential or user query belongs in these caches.

Deploy `site/league-cache.mjs` once as a private Worker without a route.
Create `LeagueScores` via a `new_sqlite_classes` migration and bind `SCORES`
in the public Worker to that class in the private script. Run
`node --test tests/availability.test.mjs tests/league-cache.test.mjs`.
Follow the [provider policy](https://openligadb.de/en/terms-of-use).
Cache public matchdays by league in browser, edge and one SQLite object
per league. The object coalesces cold reads and persists its retry deadline
before upstream I/O. The Sports view checks active rounds every three minutes
and stops on exit. Inactive rounds have up to six hours of cache time,
shortened near kickoff. No scheduled job runs. Errors back off and old
scores are labeled. Publisher links work independently of the score service.

[Static asset requests](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)
are free. Worker invocations including misses, and [Durable Object usage](https://developers.cloudflare.com/durable-objects/platform/pricing/),
have daily limits. Edge hits inside a Worker still count as Worker invocations.
Check actual usage before increasing refresh frequency.

Preserve the headers file and the paths under assets. The media service worker
executes in the browser. It needs the root scope on a dedicated HTTPS origin.

Check the public response for the security headers and cache policy. Verify
the binary hash against the staged file. A static asset host must serve the
binary as opaque bytes, with no implicit gzip decoding. The client checks its
integrity and decompresses it locally before streaming it to WebAssembly.
The build rejects any file above the 25 MiB asset limit.

## Release review

Before publishing, build in a clean checkout using Python 3.11 or newer.
The static packager checks the normal WebAssembly dependency graph with
locked Cargo metadata, original license files, room credits, game provenance, the two vendor bundles,
the policy links, decoded module digest, portable download when present
and every entry of the source archive. The release check aborts if an
input changes during packaging or an untracked build module would be lost.
Use these checks on the resulting directory.

```sh
node --test tests/availability.test.mjs tests/league-cache.test.mjs tests/site-policies.test.mjs
node tests/site-policies-browser.mjs /tmp/bluefin-static chromium
node tests/site-policies-browser.mjs /tmp/bluefin-static webkit
python3 site/check-release.py --preflight /tmp/bluefin-static
python3 tests/release-integrity.py /tmp/bluefin-static
python3 site/rust-notices.py --check
python3 tests/rust-notices.py
```

Preflight checks the local package. Before publication, complete the
[signed web inventory and checkpoint checks](../../../docs/bluefin/post-quantum-trust.md#static-site)
with the independently provisioned web publisher.

For a desktop release, use the SHA-256 recorded by the packager and test
the actual ZIP on each platform. The launchers serve unencoded responses
at `http://localhost:48327/`. CDN compression headers belong only to the
specific asset paths on the hosted site.

```sh
BLUEFIN_DESKTOP_SHA256="$EXPECTED_SHA256" python3 tests/portable.py /tmp/bluefin-static/assets/*/desktop.bin chromium
```

When dependencies change, run `python3 site/check-release.py --inventory`
to a temporary file and compare it with [web-licenses.txt](web-licenses.txt).
Review new upstream licenses, notices and assets before updating the
inventory. Refresh the accompanying texts with `python3 site/rust-notices.py --write`
and review all changes and gaps. The checker reads the locked Cargo archives
and pinned texts offline. The report lists the reviewed versions that lack
standalone package texts. It preserves their declarations and identifies each
supplemental standard text separately, even when another package ships identical
bytes. For dual declarations it includes the Apache-2.0 option, including
[Cargo's legacy slash form](https://doc.rust-lang.org/style-guide/cargo.html#metadata-conventions).
For MIT-only entries the unfilled SPDX template is for reference. The
[MIT notice condition](https://opensource.org/license/mit) still needs review.
Never fill in copyright details from author metadata. Recheck package sources,
attributions and any applicable NOTICE files before changing the pins. Use
`python3 site/rust-notices.py --write --fetch` to restore missing pinned texts.

The inventory lists candidate package versions,
declared licenses and checksums. It cannot prove all notices are sufficient or identify exactly
which code the linker retained. Extract the source into a fresh directory,
build again with the matching toolchain and compare the decoded player.
Run `python3 scripts/check-client-notices.py` at the repository root for
Apple and Android releases. See [web operations](../../../docs/legal/bluefin-web.md)
in the full repository for distribution and report handling.

Publish the static bundle together with the matching availability Worker.
Run the opt-in live check from the US and a non-US network when available.

```sh
node tests/published-policies.mjs /tmp/bluefin-static
```

Check all three policy links from Privacy before sign-in. Check the HTML,
stylesheet, source and player against the release hashes. Confirm Web
Analytics remains disabled and that unauthorized book requests stop before
a mirror fetch. Do not enable a catch-all asset fallback for catalog routes.

## Privacy and limits

- **Connect for this session** creates an empty profile in memory. Link this
  installation and ask the owner for each library separately. Lock or reload
  to discard the links. This path cannot open a saved profile, restore a
  backup, approve Remote or establish account ownership. It also works
  without WebAuthn. Cancelling a passkey prompt never selects this path.
- Use **Use existing passkey** to select a passkey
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
- There is no password sign-in or central Bluefin account database.
  Save a recovery file before clearing site data. A lost passkey cannot
  be replaced by a recovery file.
- The origin holds the credential ID, random salt,
  nonce and AES-GCM ciphertext. A fresh HKDF-derived, non-exportable key is held in memory
  while unlocked. The profile does not protect against hostile scripts running
  in this origin or someone with access to the unlocked browser.
- Reload or choose Settings → Lock Bluefin to lock the profile again.
  This locks this browser tab. Connect device keys, library authorization,
  media grants and their storage follow the existing Connect protocol.
  A passkey can restore only access previously issued by that library.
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
New backups use the .bf extension. Older .bluefin backups still import.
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

The approved iroh relay identities use fully qualified DNS names with a
final dot. When connecting to those hosts, the browser adapter removes
that dot for the HTTPS ping and secure WebSocket. The invitation, relay
policy and TLS verification are unchanged. Run
`node tests/webkit-relay.mjs --live` to verify reciprocal enrollment
with two isolated WebKit profiles through the deployed module. This
opt-in test contacts the public site and the approved relays.

For a cross-browser check, run `node tests/webkit-relay.mjs /tmp/bluefin-static`.
A mobile WebKit profile sends a private invitation to Chromium. The test
requires a saved receipt in each profile and uses the packaged player and
configured relays. Test the three-digit path separately with
`node tests/standalone-connect.mjs /tmp/bluefin-static --short --type --continuous`.

After unlocking, open **Connect** from Home. If the recipient is already in
**Linked devices**, check the device label with them and choose **Share** on
that row. There is no need to create another code.

To invite a viewer, choose **Share library** on a profile allowed to share.
Select the collection and choose **Create library link**. Use **Share link**
to send the invitation privately, or **Copy link** if sharing is unavailable.
The recipient opens Bluefin and uses the passkey action to connect.
Approve the matching library request on the trusted host. The guest can
play compatible media from that collection. They receive no Remote,
administration, storage, request, transcoding or invitation privileges.
Only the owner can select **Friend** separately to allow one further
level of read-only sharing. Each recipient has a separate identity.

For pairing alone, select **Link device only** or **Create a code**.
The default lifetime is 30 minutes. You can choose between 30 seconds
and 24 hours. Keep both browsers open during the exchange.

- **Copy code** and **Share code** send the three digits shown. The other
  person opens **Connect**, enters the code under **Join with a code** and
  taps **Connect**. Both people choose **They match** only after comparing
  both screens. The code locates a device and grants no library access.
- **Share link** and **Copy private link** send a one-use invitation.
  The URL fragment is private. Treat the entire link as sensitive. A preview
  cannot redeem it. Opening a link and choosing the combined passkey action
  starts the request. Pasted links require a separate review. Editing the
  displayed code discards a pasted invitation.
- **Saved requests**.
  The browser saves the accepted request in the local profile and retries
  while both devices are reachable. A previously issued long private code
  can still be pasted. **Check connection** wakes the saved request.
  **Cancel saved code** clears an unresolved lookup. **Cancel request**
  stops an unconfirmed invitation and returns to an empty code field.
  Closing Connect keeps a saved request available for automatic retry.
  Once confirmation has started, Bluefin keeps the receipt so both
  devices can recover the same result.
- **Image**. Expand **QR code and other options** and use **Save QR** to download the PNG. Select **Open QR image or invitation file**
  on the other browser, choose the image, then select **Connect**. You can
  also drop or paste an image. The browser reads the image locally.
- **File**. Expand **QR code and other options**, then choose **Save
  invitation file**. The recipient opens the text file in Connect and reviews
  the link before connecting. The file expires with the original invitation.
- **Revoke invitation** retires the unused invitation. Keep QR images and
  private links out of logs, reports and public screenshots.

A complete invitation can be saved while its issuer is offline. Unlock
the same profiles before expiry so the devices can exchange receipts.
An open invitation can stay active while you use your own library.

**Device linked** confirms the two browsers recognize one another.
[Share a collection](../../../docs/bluefin/standalone-device-links.md#share-a-collection-from-the-browser)
with that recipient, select **Friend** or **Read only** and choose
**Confirm sharing**. Approve the matching request on the trusted library
host. Once the grant arrives the recipient can open the library directly.
**Stop sharing** on a device withdraws its library access. Neither level
gives anyone Remote access.

**Use existing passkey** can restore a previously saved library from a reachable
host. A persistent profile uses a second WebAuthn PRF result to encrypt its
approved library session and derive separate discovery and authentication keys.
The library stores the sealed session, a listener key and a verifier locally.
A fresh browser uses its own device identity and does not inherit outgoing
sharing rules. Revoking the library session invalidates its sealed copy.
Recovery requires the same passkey, a compatible provider and the original
web origin. Keep a profile backup to recover settings and device links.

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
| `--short --type --continuous` | Type the three digits without first reloading and confirm the match on both screens. |
| `--short --clipboard` | Use Chromium's in-memory clipboard on headless Linux. |
| `--short --decline` | Declining on either screen prevents linking. |
| `--image` | Download and decode the PNG, reject an invalid file, import the PNG and confirm. |
| `--manual --restart-recipient` | Close both profiles, restore the request on Home and verify reciprocal delivery without re-entry. |
| `--manual` or `--paste` | Paste the longer code or an invitation link. |
| `--paste --clipboard --continuous --replace-saved` | Restore a request with its issuer offline, cancel during a check, reload and pair with a different issuer. Set `BLUEFIN_UPGRADE_SITE` to a second build directory to exercise an upgrade. |
| `--resume` | Save the request, reopen the original profile and finish linking from Home. |

### Update and delivery checks

The browser requests a patch only for a matching, verified player. The
build aligns similar code and predicts renumbered Wasm call operands.
Sparse byte corrections cover every remaining difference. Test the encoder
and browser decoder together with `node tests/player-delta.mjs`. The final
size and digest must match the full release before any patched code runs.

Only release JavaScript and CSS opt into HTTP compression. Check with
`Accept-Encoding: br, gzip` that those assets remain immutable and decode
to the original files. Keep `no-transform` on HTML (including missing
routes), the media worker, policy and binary downloads.

The first Home rendering and visible art take priority. Once settled, the
library reads one tab at a time, reusing any in-flight page when opened.
Only first pages are prepared. Programme windows, playback and search are
never started speculatively. Leaving a folder retains recent landing pages.
A refresh or changed account retires the tab reads.

Foreground pages share one elapsed-time tick. Unknown-length responses use
an indeterminate bar. The audio and video notice appears after 800 ms of
waiting and samples once per second until playback resumes or stops. It
shows the contiguous buffer ahead of the playhead against a three-second
window. This display never delays playback or changes the decoder settings.
Mesh and managed stream rates come from existing payloads. When a browser
only exposes time ranges, the fallback reports seconds buffered per second.

### Verify automatic download placement

Run `node tests/browser-storage.mjs chromium` and repeat with `webkit`.
The fixture checks three accounts, available space, stale grants, revocation
and manual selection. To exercise two browser profiles against a disposable
server, use the candidate environment documented at the top of
`tests/static-mesh-handoff.mjs` and run the following command.

```sh
BLUEFIN_TEST_AUTOMATIC_STORAGE=1 node tests/static-mesh-handoff.mjs /tmp/bluefin-static
```

## Personal music imports

Open **Music → + → Import music lists** with a connected library. This route
does not use a streaming service login, application ID or developer key.

- For [Spotify account data](https://support.spotify.com/us/article/understanding-your-data/),
  unzip the export and select the playlist JSON files and YourLibrary.json
  together. Leave account details, activity and payment files out.
- For [Apple Music on Mac](https://support.apple.com/guide/music/mus27cd5060f/mac),
  use File → Library → Export Library. A library XML file can include saved
  songs that are absent from playlists and tracks marked as loved or favorite.
- For other services, choose CSV or TSV with title and artist columns, or
  paste a table with headers or one artist - title pair per line. A share
  URL or an opaque ID cannot supply the track list.

Choose one collection for review or **Save matches for every collection**.
The importer accepts up to 200 lists, 8 MiB per batch and 3,000 tracks
per list. Choose smaller exports if the source exceeds those limits.
For a connected Music Assistant profile, the playlists and favorites option
and the saved songs option can also be selected independently. Saved songs
and favorites become private playlists, without changing account ratings.

Bluefin searches the connected library by title, checks recording evidence,
and saves the first occurrence of each matched recording in an automatic import.
Individual, manually reviewed playlists can retain repeated entries. The review list holds unresolved recordings
in memory for this import. Select **Search** to check a title and artist in
Music search. Request actions depend on the matched result and permissions.
No request is submitted automatically. Switching accounts or clearing the
list discards the review data. There is no continuous background sync.

The separate online importer reads Spotify's official Web API with Authorization Code
and PKCE. It requests only `playlist-read-private` and `user-library-read`.
The selection contains the signed-in user's own playlists and Liked Songs;
followed and editorial playlists are excluded. Collections exceeding 3,000
entries are rejected without partial import. Sign-in defaults to importing
the owned collections as one batch. Uncheck the automatic option to choose
one collection. The batch is limited to 200 collections and 8 MiB. Only
unambiguous library matches are saved. Bluefin does not modify Spotify.

**Music → Add Music → Music Assistant** works with a separate server.
Sign in using a built-in Music Assistant account or a profile token. Select
**Connect and import** for playlists and favorites. Saved songs are optional.
**Control speakers** and **Home Assistant** never start an import. The latter
can check for an existing Music Assistant installation, operate available
players and run explicitly confirmed scenes and scripts. The browser sends
credentials only to the specified server and forgets them when the panel closes.
The full Music Assistant view uses its own login and browser storage.

The web client uses the signed-in library's Spotify registration at
`Bluefin/MusicServices/Configuration` if its callback exactly matches
`/music-auth` at the site origin. A deployment can also supply
`globalThis.bluefinMusicSources = {spotifyClientId: 'PUBLIC_CLIENT_ID'}`.
The personal app option is a fallback. Register the exact redirect URL
in Spotify's dashboard. Account access depends on the app tier and allowlist.
Never supply a client secret. Spotify tokens stay in dialog memory. The
callback immediately removes the single-use authorization code from its URL.

If a provider read fails, retry from the source. Once matching starts,
**Retry unsaved playlists** reuses only failed collections for this session.
Browser-local playlists and their index commit together in IndexedDB.
On a fresh import Bluefin checks existing playlists again before saving.
A changed playlist with a conflicting name requires manual review.
Third-party servers without atomic creation may race concurrent clients.

The callback uses BroadcastChannel with random state so that the site's
strict opener isolation can remain on callback documents. A postMessage fallback
checks the callback origin, popup source and state. Callback documents and script
are served with `Cache-Control: no-store`; the callback document permits only
same-origin scripts and has no API connection permission. The main site's
existing HTTPS connection policy permits Spotify's token and API endpoints.
Spotify authorization adds no third-party scripts.

Apple Music uses Apple's standalone, hosted MusicKit v3 SDK, loaded only after
selecting Apple Music on a configured deployment. **Sign in with Apple Music**
calls `bluefinAppleMusicSource.authorize()` in the click gesture. The importer
reads the library playlists, including Favorite Songs where available, and saved
songs. It passes recording metadata for matching and stores private playlists
of Bluefin IDs. Browsing and subscription playback stay bound to MusicKit.
The bridge's typed contract is in `site/apple-music.d.ts`. Its change event is
`bluefin-apple-music-changed`; the library must remove Apple rows whenever
`authorized` is false. Call `bind(accountKey)` when the active Bluefin account
changes. All playback and queue controls remain inside official MusicKit.

The optional site Worker handles `POST /catalog/apple-music/token`. Set Worker
secrets `APPLE_MUSIC_PRIVATE_KEY` (the MusicKit PKCS#8 signing key),
`APPLE_MUSIC_TEAM_ID`, and `APPLE_MUSIC_KEY_ID`, plus `APPLE_MUSIC_ORIGINS` as a
comma-separated allowlist of exact HTTPS origins. The browser never receives the
private key. The endpoint checks the exact request origin and issues a 15-minute,
origin-bound ES256 developer token with no caching. It accepts no user token or
library data. Route this endpoint through `scripts/bluefin-edge/player.mjs` before
static assets. Missing configuration leaves a useful setup state without loading
the SDK or requesting an Apple account login. No signing material is bundled.

The main document permits Apple's exact SDK host in both script directives and
uses `same-origin-allow-popups` so Apple's sign-in window can communicate back.
MusicKit remains a separately loaded official library; it is never downloaded,
modified, bundled or rehosted. Apple library content is used only for authorized
library browsing and user-initiated MusicKit playback. Tests use disposable
responses and ephemeral signing keys; live authorization, subscription and browser
DRM checks require the site's owner to configure and test an eligible account.

Provider references checked for this implementation:
[Spotify developer policy](https://developer.spotify.com/policy),
[Spotify PKCE](https://developer.spotify.com/personal/documentation/web-api/concepts/authorization-code-pkce-flow),
[Spotify scopes](https://developer.spotify.com/personal/documentation/web-api/concepts/scopes),
[Apple MusicKit](https://developer.apple.com/musickit/), and
[Apple user authorization](https://developer.apple.com/documentation/applemusicapi/user-authentication-for-musickit).
Spotify's policy permits the transfer of personal data and the metadata of the
user's own playlists. This integration does not import other users' playlists.

Run the disposable provider checks without real accounts:

```sh
node --test tests/music-panel.test.mjs tests/music-sources.test.mjs
node tests/music-sources-browser.mjs
```

The browser check requires Playwright and Chromium. It exercises sign-in across
an isolated popup, callback state and token exchange, playlist ownership, metadata
handoff, Apple fallback, empty provider storage and reload. Network destinations
and provider responses are intercepted locally. Live provider authorization still
requires valid app registration and an eligible user account.
