# Bluefin GPUI

[Games, controls, personal libraries and Connect rooms](GAMES.md)

The same Rust view runs on desktop and the web, including packaged WebAssembly
hosts for Android, iPhone, iPad and Mac Catalyst. The [Apple TV build](tvos/README.md)
renders the view directly into a UIKit Metal layer. The desktop package includes
the local library runtime.
This target uses [Mesa Hills Research’s GPUI fork](https://github.com/mesa-hills-research/gpui)
for the desktop and WebAssembly platform implementations. The [local changes](vendor/README.md)
keep horizontal and vertical gestures separate. The tvOS build uses the upstream
GPUI 0.3 UIKit platform with a small set of Apple TV adaptations.

The browse surface keeps a scroll handle for each row. Each gesture has one
scrolling axis. A new drag can interrupt momentum and choose another axis.
The visible cards and their immediate neighbors retain full shelf spacing.
Actions resolve the current source and media ID at activation time. Data jobs
wake the view on completion. Pure scroll frames skip source reconciliation.
The first layout measures wrapped headings and rows. Subsequent frames keep
the measured space for distant content, including horizontal shelf offsets.
The browser drives animation with its display clock. Short glides use time
between input samples and stop requesting frames once settled.

For input regression coverage, run
`cargo test --locked --features render-tests --lib`. The phone tests feed touch
events through GPUI window dispatch and inspect offsets, selection, cancellation,
card identity, and the number of source passes. The Apple host suite also
exercises touch input against the packaged WebAssembly release.

### Library drawing benchmarks

Run the following on both revisions with the same profile and host load.

```sh
cargo test --release --locked --features render-tests --lib -- \
  --ignored --exact --test-threads=1 --nocapture \
  touch_tests::measure_large_library_scroll \
  touch_tests::measure_library_page_draws \
  touch_tests::home_library_runtime
```

Check that all three tests ran. The first measures 32 warmed draws per
1,000-title layout, artwork updates and a 10,000-title scroll. The second
measures 64 draws each for Home and Movies A–Z with 10,000 titles and
128 saved positions. The third times Home selection and grouping.
Report the median, tail and maximum where available. Keep the initial
layout time separate. These headless tests exclude GPU presentation and
display scheduling.

For Home selection and grouping with 10,000 titles and 128 saved positions,
run the following from this directory. The timer includes the first lookup
after saving history. Compare the medians across multiple runs on each revision.

```sh
cargo test --locked --features render-tests --lib \
  --config 'profile.test.package.bluefin-gpui.opt-level=2' \
  home_library_runtime -- --ignored --nocapture
```

To time Connect frame processing, run
`cargo test --locked --release -p mesh-connect --no-default-features --test response_parts -- --ignored --nocapture`
from the repository root. Each sample covers one MiB in 8 KiB chunks. The
benchmark compares the old JSON object path with typed serialization and
deserialization in the same process. It excludes encryption, network I/O and
media decoding.

The shared surface reads the production device source preferences and reviewed
public catalog. Home, Movies, Music, Books, Audiobooks, Live TV, Search and
Sources use real catalog identities. Discover presents artwork-led shelves grouped
by collection, artist or genre. Artist cards open the connected artist's albums. Audiobook
cards open their complete chapter list. All titles keeps the sorted, filterable
list available on every media page. Portrait layouts pin four sections.
Apple TV keeps More, Search and Connect in a fixed sidebar. Press Left
from the start of a row or Back from a main page to reach it. Select
opens the highlighted section. Right always returns to the previous control
on the current page. To move a shelf, select its heading, move it with Up
or Down and select it again to drop it. Back cancels the move. To reorder
sidebar sections, choose **More → Edit** and select an arrow. The order is saved
on this device. Other landscape clients can switch between a sidebar
and top bar in Settings.

Search accepts platform text input, IME composition and paste. Results match
titles, creators, categories, descriptions and sources, with category/source
filters and featured, title or creator sorting. On discovery shelves, select the cover to play, read, or
open a title. Use the information button for details, hold Select on a remote,
or press I on a keyboard. On Apple TV, Down from a poster reaches its
information button when present. Up from the shelves returns to the full
feature. Use the view selector above it to browse the full list.

Movie shelves use portrait covers. Featured videos and Details put the title
and controls directly over the full-width image. In top bar mode the bar floats
above the image. Wide artwork keeps its original proportions in a 16:9 area.
Other aspect ratios can leave space at the edges. The library's Logo image
takes the place of the title when available, with plain text as a fallback.
Episodes use the series logo and their own still. A missing backdrop can use
a library thumbnail or the original cover. Continue Watching keeps a wide
layout for both episode stills and movies.

The `rendered_art_keeps_all_edges_on_phone_tablet_and_tv` test checks the
visible edges and aspect ratios of 16:9, 4:3 and 2.4:1 images on a WGPU adapter.
Use the same flags as the layout captures below.

Glass is on by default. Settings remembers a choice to switch it off. The material uses GPUI
gradients and translucent highlights. It does not sample the screen or
change the platform's system material.
Publisher-only entries open their details first and have a separate source link.

Books and Audiobooks have separate destinations. Search covers both formats and includes loaded titles. Opening either destination
loads Internet Archive editions, with subject filters and paging up to 120
works per format. A supported Archive book opens a revalidated plain-text
resource in the reader. Other works retain a publisher link. The GPUI
app fetches up to three covers at a time and cancels pending loads when leaving
the shelf. The reviewed books are arranged in genre shelves. A cover request accepts an
Archive work identifier or a numeric Gutenberg edition. The browser uses
the Bluefin public read service. Apple and Android hosts can request those
JPEGs directly. Shelf thumbnails use fixed publisher hosts and a 256 KiB limit.
On opening a book, the reader can request its full jacket separately, up
to 1 MiB. The illustration fits inside the binding without stretching or
cropping. A missing jacket leaves the shelf cover or a typeset title in
place. The book keeps the same dimensions through loading and page turns.
Select All titles to browse the same works alphabetically.

Live TV opens the guide in local time. Left and Right move through the schedule
in half-hour steps. Choose Now or press Home to return. Up from the first row
moves to the controls. At Now, press Left to focus the channel star and Select
to toggle it. Another Left moves to earlier listings. Choose Explore to browse
TV and radio. Search in the guide filters channels and loaded listings and
looks up channel names and categories in the public directory.

The guide uses the existing device preferences for the IPTV.org directory and
broadcaster region. Public pages load in groups of 40. Selecting a channel
resolves its identity again before playback. Public schedules depend on the
available broadcaster feeds. A channel without listings can still play live.
Favorites for public channels are saved locally. Connected library favorites
use the signed-in account. Select an upcoming library program in the guide or
Search and choose Record this program to request a single DVR timer. This
requires recording access and a configured DVR on the owning library. Bluefin
checks the program, channel and times against the current recording defaults
before submitting. Direct public streams have no library DVR.

Project Gutenberg requires a United States selection in Sources. Read opens
complete UTF-8 editions within the platform's response limits. Bluefin
checks publisher markers for catalog editions and verifies pinned digests for
the two fixed editions. The full-screen reader paginates at UTF-8 boundaries
and preserves credits. On the public site, an allowlisted numeric edition
route retrieves the plain text from a fixed mirror without sending profile
data or cookies. The same 4 MiB reader limit applies to those downloads.
Store listings offer a separate Read in Bluefin action when a readable
edition with the same title and author is available from an enabled source.
Unsupported editions retain a publisher link.

Reviewed LibriVox works expose all supplied chapters in order,
with previous/next chapter controls during playback.

Selecting a title checks its source preference again. Source, master library,
content-country and live-TV choices are editable and persist in the production
preference stores. No test server, token or private library is compiled into the
app. The desktop uses Bluefin's existing libmpv service. The web build uses a
browser media element with native controls, so HLS requires browser support.
Browser full-text reads and the guide use the existing anonymous
`/Bluefin/Public/v1/read` service on the app's origin; a static-only host reports
that the service is unavailable and still offers the publisher page. Native
reads use the existing bounded Rust clients. Guide rows always identify known
live channels, and missing schedules are shown as unavailable.

Arrow keys move through titles, Tab switches to navigation, Enter activates a
title and Escape returns. `/` or Ctrl/Cmd–F opens Search. In Search, Escape,
Enter or Down finishes editing. More, Sources and Guide also support arrow and
Enter navigation. In the reader, Left/Right changes pages.

## Connect and sources

Use **Settings → Bluefin Connect** to show an invitation, enter a one-time
code, or review linked devices. Scanning opens an invitation for confirmation.
The mobile hosts open native Connect so the WebView never receives pairing
credentials. Native playback remains available for signed-in users.

**Settings → Sources** has the optional server address and password form for
Jellyfin-compatible libraries, existing profile setup, and Plex linking.
Plex uses a PIN approved at plex.tv/link. Its library, search and artwork
requests stay in the session. Opening a Plex title hands off to Plex Web.
Each Plex listing currently returns up to 100 items. A provider can see
network requests to its service. Device pairing does not make them anonymous.

### Remote

Open **More → Remote** or **Settings → Remote**. No library sign-in is required.
The feature is for personal access to authorized computers and material you
have permission to transmit. Check applicable service terms and local law.
A subscription or ownership of a computer alone does not establish streaming
rights. Respect capture restrictions, household limits and blocked output.
Bluefin adds no provider login, recording, content extraction or DRM fallback.
Use the provider's app, approved player or website for subscription playback.
Remote cannot verify a host's content rights or turn a blocked video into an
authorized stream. See the [engineering and release review](REMOTE.md).

**Your devices** uses your existing Bluefin sign-in on the passkey-enabled
website. On both devices, use the same synced personal passkey and the same
site origin. Your passkey provider must support the WebAuthn PRF extension.
A second credential for the same account cannot authorize this session.

1. Open **Remote**. If the device is missing, choose **Link a device** once
   and approve it in Bluefin Connect. A device-only link is sufficient.
2. Choose the device. Opening Remote checks the linked devices over Connect.
   Recognized devices show a platform such as Mac or iPhone. Choose **Rename**
   during a call to save a private nickname on this player. An unlocked, visible
   compatible Bluefin app answers automatically. The same personal passkey
   allows Home, Movies, Series, Music and Play / Pause without a second
   prompt. Compatible clients also show the live Bluefin interface. This
   contains the app canvas only. A notice lets you disconnect. These
   buttons cannot enter text, open Settings or choose a capture target.
3. To share other apps, select **Choose a screen** on the sending computer and
   confirm the window or display. Check private windows and notifications first.
4. Audio is optional, subject to browser support, and starts muted. Use
   **Disconnect** or your browser’s stop control to finish.

Connect routes the session to the saved peer. Both ends need the same
passkey-derived proof before sending any screen data. A library grant,
a device link alone or an invitation to a room cannot authorize viewing.
Screen sharing defaults to view only. For keyboard and mouse control,
use the [Rust host and browser bridge](desktop/host/README.md) on the sharing computer. Check **Allow keyboard and mouse**, choose the entire display
and approve the local prompt. The viewer can then choose **Take control**.
Press Escape to release control. Stop sharing to end access. Control grants
access to applications and files across the whole desktop. Stay present.

**Host this desktop** keeps one approved display available to linked devices
using the same personal passkey. Keep
Bluefin unlocked and visible. Each new viewer must authenticate. The viewer
can choose **Take control** after its first desktop picture. Disconnecting
releases held input and ends transmission. The host stays ready until you
choose **Stop hosting**, lock or quit Bluefin, or revoke permission. Stay present.
This mode keeps the local capture and helper open between calls. Audio is off.

This preview requires two compatible screen protocol v4 clients. Video,
optional audio and approved input share a passkey-bound Connect stream.
Browser iroh uses relays that see connection metadata and traffic volume.
The public relays are intended for testing. Sharing video also needs Chromium
WebCodecs and media track support. The app buttons work without video codecs.
The separate Moonlight gateway is outside this protocol.
Switching to a shared application keeps sending. Hiding a connected viewer,
locking Bluefin or losing the connection ends the session.

**Optional Moonlight gateway** uses Sunshine and a separately installed,
trusted Moonlight Web gateway. Linked-device control works independently.

**Moonlight Web** in the static browser build opens a separate review.
Pair Sunshine and test Desktop at your gateway first. Paste its complete
HTTPS Desktop URL, such as
`https://desk.home.example.org/stream.html?hostId=1&appId=2`.
Use a separate, trusted DNS name with a valid certificate. Use the gateway's
own IDs. Keep credentials and tokens out of the URL. Check the full origin
before opening sign-in or choosing **Connect to desktop**. Never enter
Bluefin credentials on the gateway. Bluefin cannot determine which application
a gateway has assigned to an ID.

The gateway runs in a sandboxed frame and owns authentication, input and
streaming. It can receive network details and actions and can keep its own
session data. **Disconnect** removes the frame. Sign out of the gateway and
lock the computer separately. Browser cookie partitioning, framing policies,
device permissions or gateway settings can prevent streaming. Keep protections
enabled. In that case, use the native client or self-hosted setup below.
A Bluefin Connect session cannot grant access to a Moonlight desktop.

**Native clients**

* Android 9 or later (including Android TV), iPhone, iPad, Mac Catalyst and
  visionOS can open a Moonlight Web Desktop link in an isolated browser
  surface. Use a link such as `https://desk.home.example.org/stream.html?hostId=1&appId=2`.
  Verify the displayed host before connecting. The desktop page handles
  login, transport and input. Capabilities depend on the installed WebView,
  WebKit and device. No native library bridge is installed in this view.
* The Rust desktop client (Linux, Windows and macOS) and Apple TV use the
  Desktop link and a dedicated Moonlight Web username and password. Enable
  WebSocket transport on the gateway role. A trusted TLS certificate is
  required. These clients target the 3.1.1 protocol, requesting 1280 × 720
  H.264 SDR at 60 fps and 10 Mbps. Actual throughput depends on the host,
  decoder, link and device. The Rust client uses the installed libmpv for
  H.264 and stereo Opus and supports left clicks and discrete keys. Press
  Escape or disconnect to exit. Losing window focus disconnects.
* Apple TV sends arrows, Enter and Space from the focused video. Use Back
  to disconnect. AVFoundation renders H.264 video and decodes stereo
  Opus with a bounded playback queue. This client requires the interactive
  gateway. Check sound and remote control on the target device.
* Disconnect closes the viewer. The Rust desktop and Apple TV clients also
  request logout for their own Moonlight Web session. A network failure,
  process exit or interrupted sign-in can leave a session active. Use short
  gateway expirations, sign out of browser sessions and lock the host
  separately. Use a private network and only a host and gateway you trust.
  A valid link cannot prove who operates a server or which program its ID
  launches. Configure the gateway for the user's own desktop and verify
  the application mapping there. Never include secrets in the link.

If you receive no picture, check whether the gateway can display the paired
desktop with an ordinary test window. Check the host display, video encoder,
WebSocket role and gateway connection to Sunshine. Audio alone does not
confirm that video is reaching the gateway. Stop if the app blocks capture.

**Gateway setup**

Step 1 applies to all interactive clients. Steps 2–4 configure the optional
embedded gateway for a regular self-hosted Bluefin browser build.

1. On a private network, set up [Sunshine](https://github.com/SunshineStream/Sunshine)
   and a trusted [Moonlight Web gateway](https://github.com/MrCreativ3001/moonlight-web-stream/tree/v3.1.1).
   This third-party gateway handles the desktop stream and input. Protect
   initial setup before allowing access. In 3.1.1 the first login creates
   the administrator. Require authentication, create a dedicated non-admin
   account, restrict its host and application access, and test Desktop
   directly first. Review gateway logging and ICE settings. Its default
   STUN servers can disclose IP addresses to Google. Keep both services
   private and current. Do not expose an unauthenticated desktop.
2. Serve Bluefin and the gateway over HTTPS from separate trusted sibling
   hosts in the same site, such as bluefin.home.example.org and
   desk.home.example.org. Use host-only Secure and HttpOnly session cookies
   and keep Strict SameSite protection. Use the gateway at its origin root.
   Permit only the gateway origin for this additional frame in Bluefin's
   Content-Security-Policy. Set `frame-ancestors 'none'` on Bluefin and
   `frame-ancestors https://bluefin.home.example.org` on the dedicated stream
   page. Restrict other gateway pages against framing. Do not relax shared
   site policies or use wildcard origins. If framing is denied, the
   integration stays unavailable.
3. Run `./build-web.sh dist` and enable the commented `bluefin-moonlight`
   meta element in the deployed index.html. Use the exact Desktop stream
   URL from your paired gateway. Only /stream.html with numeric hostId and
   appId in that order is accepted. Keep secrets out of the URL. Verify the
   IDs again after changing hosts or applications. Bluefin cannot inspect
   the gateway's application mapping.
4. Choose **Open my computer with Moonlight**, check the displayed host,
   sign in on the gateway's own tab and return to select **Connect to
   desktop**. Keyboard, pointer and gamepad support depend on the client.
   Bluefin grants no clipboard, microphone, camera, screen capture or
   top-level navigation permission to this frame. Disconnecting removes
   the frame. Lock the remote OS and sign out of the gateway separately.

The old standalone viewer URL offers only a link back to Bluefin. It cannot
start capture, accept a pairing code or launch the player.

Run `node tests/remote.mjs chromium` and `node tests/remote.mjs webkit`
with Playwright installed. Use `node tests/remote-viewer.mjs dist` to verify
retirement of the standalone viewer. Run `node tests/remote-static.mjs SITE`
to exercise Connect, sign-in, streaming and rejection of a different passkey. Both desktop interfaces share the Rust session
implementation. In `../bluefin-universal`, run
`cargo test --locked --lib remote::tests -- --include-ignored` to exercise the
WebSocket transport and live decoder with libmpv and FFmpeg with libx264. The tests use local fixtures. Chromium exchanges
encoded frames over Connect using a synthetic screen. For a full deployment check,
use two fresh profiles, share a disposable test window, verify sound opt-in,
then disconnect from each end and check that capture stops. Verify the
gateway separately with a paired, non-sensitive test desktop.

## Run on desktop

For the combined app, use the [desktop packager](../bluefin-runtime/README.md).
A new profile opens its private library automatically. The embedded service
only listens on loopback. Adding a linked source leaves the device library
available. Protected settings require an administrator account. Use a fresh
directory for the output, then run the launcher from that directory.

~~~sh
python3 ../bluefin-runtime/package.py /tmp/Bluefin
/tmp/Bluefin/bluefin
~~~

For the UI alone, run the commands below.

Use a recent Rust toolchain, libmpv and the platform development libraries for
GPUI. Linux uses X11, xkbcommon, xkbcommon-x11, fontconfig and a WGPU adapter.
Run these commands from this directory.

```sh
cargo run --locked
cargo run --locked -- --television
cargo test --locked --lib
cargo test --locked --features render-tests --lib
```

The optional rendering test runs without a display using a WGPU adapter. It
checks the dimensions, content, initial scroll position and background pixels
of the captures across light and dark layouts at 1×, 2× and 3×. Optional
publisher tests verify a full text, two pages of each format and decoded covers.
Set `BLUEFIN_RENDER_PUBLISHER=1` to include real publisher data in the two
desktop book captures.

```sh
cargo test --locked --lib publisher_ -- --ignored
mkdir -p /tmp/bluefin-renders
BLUEFIN_RENDER_DIR=/tmp/bluefin-renders cargo test --locked --features render-tests --lib capture_layouts -- --ignored
```

## Keep the texture consistent

The checked-in PNGs in `../bluefin-universal/assets/material` are the shared
backgrounds and selection tint. Each texel covers one physical pixel. Stretching
the image to fit a view makes the grain look cloudy on large screens.
The material test compares the Apple and Android copies byte for byte and
checks the median colors, local brightness and tile edges.

Normal builds need no reference images. To recalibrate with the four original
1254 × 1254 light and dark PNGs, run `cargo run --locked --example material --`
followed by all four paths. The generator samples only the blank margins,
removes local shading, and limits brightness changes to one sRGB step.
Periwinkle uses the dark grain over the wordmark color. Regenerate the
platform icons on macOS with `swift ../bluefin-apple/tools/DrawIcon.swift --all`
followed by the path to a staging directory. Review the generated assets
before replacing the checked-in icons.

## Standalone browser app

The [static-site build](site/README.md) runs the shared GPUI client in WebAssembly
and protects local preferences with a passkey. It requires no Bluefin account
service or server-side application code.

## Build for the web

Install the wasm32-unknown-unknown target for nightly and wasm-bindgen-cli 0.2.130.
The single-threaded web host does not require shared memory. Deploy the contents
of the output directory together on a secure origin that serves WebAssembly.

```sh
./build-web.sh dist
```

Serve the whole directory including the generated snippets, media worker,
licenses and mesh policy. A deployment under `/web/bluefin/gpui/` can use
its own origin for the library. The worker runs on HTTPS and has only this
directory's scope. A standalone static host cannot run the native database
or answer private API calls. Package this same output with the
[Apple host](../bluefin-apple/README.md) or [Android host](../bluefin-android/README.md).

## Coverage

The desktop package runs a local library service. The browser, Android and
Apple builds use host features and connected libraries. They do not embed the
whole server. Some administration panels, offline downloads and device playback
services still need the native interface. The shared sidebar uses gradients
and the sampled Bluefin material.

### Search and requests

Choose **My library** to limit results to your libraries, or use the media,
person, year, genre and studio filters to narrow a search. On TV, press Up
from the first result to reach the filters and Left or Right to move between
them. **More results** loads another page when the service provides one.

**All** can send your query to a connected library's discovery service after
a short typing delay. The library may forward it to its configured providers.
Movie, TV, person and music filters can also search metadata through the
library. Open **Details** to follow a credit to a person's other work. A
matching library entry can play directly. Regional service links open the
specific title where supported. The provider checks your subscription.

The named online search button sends the query to the listed public catalogs
only when selected. Books and audiobooks can use the Apple directory.
Internet Archive can supply authorized text and audio, including chapters.
Availability depends on source preferences, region and publisher rights.
If one directory fails, results from the others stay usable.

Check account permissions in **Settings → Sources → Search & requests**.
On desktop, sign in as an administrator of your Bluefin server, choose
**Set up Seerr**, enter its address and API key, enable the connection and
map each viewer to an existing Seerr account. Review the changes before
saving. A direct HTTPS session or the launcher's own local server is
required for configuration. Credentials remain with the owning server.
Set up Radarr and Sonarr separately in **Seerr → Settings → Services**.
Linked phones, TVs and the public web app use the approved viewer grants.

Bluefin Connect keeps device credentials on the authenticated connection.
If the library uses a session-only catalog adapter, its operator can also
configure a mapped service for linked devices. Store its standard discovery
settings in `bluefin-linked-discovery.json` alongside `bluefin-discovery.json`,
readable only by the service owner. Set `sessionCatalog` to false, use a
service credential and enable the intended audience. Match the primary
revision, viewer IDs and upstream account IDs. Bluefin checks both sets
of grants and uses the more restrictive permissions. Restart the library
instance after changing this optional file. Reconcile it after a primary
settings update. Missing, invalid or stale mappings disable this route.
A library already using mapped Seerr accounts needs no additional file.

For a server-hosted administrator dashboard, run
`./build-web.sh /path/to/new-directory --web-admin` and serve that build at
`/web/bluefin/gpui/` under the owning server's base URL. Open
`/web/bluefin/gpui/#discovery` and sign in as an administrator on that server.
Keep this build on the server. Apple and Android packaging reject it.
Use the standard build without the flag for devices.

Select **Details → Request options**, choose any required seasons and confirm authorized use.
**Submit request** sends the library's action ticket and selected choices to
that same signed-in library. Only request media you have permission to obtain
from an authorized source. Approval, acquisition, import and scanning belong
to the configured services. A successful submission only confirms receipt.
On Apple, the app replaces action tickets with temporary handles and validates
the selected choices before forwarding a submission.

### Music, podcasts and video

**Shuffle** plays up to 160 songs from the current Music view. Its count
reflects the eligible tracks. Load more results before shuffling to include
later pages. If your Apple device has connected tracks on this page, its
native queue takes priority over free streams. On Apple TV, shuffle requires
a connected music library.

**Holiday songs** starts on. Switch it off to skip songs with seasonal genre,
album or title information in new shuffles on this device. This is a best-effort
filter. You can still select any song directly. On TV, move up from the first
song or featured item to reach these controls.

See [Sing playback and timing](SING.md) for supported audio paths and tests.

**Now Playing** shows available cover art, track information and a seek bar.
Favorite a track, open the queue, select lyrics or collapse the player while
browsing. Output selection depends on the browser and device.

**Podcasts** searches a reviewed index of 21 shows locally. **Subscribe**
adds a show to Following on this device. **Play Latest** opens the newest
listed episode. Search inside a show filters episodes. Back restores the
previous show query and position. Episodes stream directly from publishers.
The browser uses reviewed snapshots of publisher feeds where cross-origin
feed reads are restricted. Those lists update with the catalog.

**TV Shows** and **Movies** each have Discover and All titles. Public TV
includes classic series from the Internet Archive. **Play** starts a film or
the first available episode of a public show. **Resume** continues playback.
Use **Details → Episodes** to pick another episode. Connected libraries can
require season selection. On the web, playback uses the device's video
controls. The browser can require a tap to enter full screen.
Home and Search also include film extras and unclassified video files.
These stay out of the movie and show indexes.

**Continue** returns to books and on-demand media in the current profile.
Books save a text position so changing the page size preserves your place.
For series, podcasts and audiobooks, finish an installment to advance the
selection when another is available. Reopen local files after a reload to
restore access. Clearing the profile removes its local history.

YouTube guest highlights use publisher feeds. Signed-in search requires a
configured provider. Playback and sign-in use official YouTube surfaces.
Availability and subscription features depend on the viewer, provider and
platform. Apple TV can hand off to YouTube. It has no WebKit player.

### Sports

One competition selection controls scores and plays. **More** opens the
provider directory and favorite order. The field view uses reported positions
for supported sports. Events without coordinates still show available plays.

**Where to watch** appears below the score. It checks connected guides at
the scheduled start, independently of browse filters. A live listing can
open its channel. An upcoming listing offers a separate action to tune the
station early, and a viewer with DVR access can open recording options.
A listing alone cannot verify a signal. Provider links open externally,
and a reported market cannot confirm local rights, blackouts or access.
The NFL guide asks for a ZIP code on its own site.

The render suite captures desktop, phone, TV, landscape, dark, Movies, Music,
Books, Audiobooks, All titles, Live, Guide, More, Sources and Search layouts. Policy tests cover source switches, removals,
territory gating, native playback admission, source-preserving search, full-book
pagination and Unicode input. A GPUI interaction test exercises remote navigation
and the platform input handler without writing device preferences.

## Credits

The Big Buck Bunny and Sintel thumbnails are from Blender Foundation films licensed under
[Creative Commons Attribution 3.0](https://creativecommons.org/licenses/by/3.0/).

* [Big Buck Bunny](https://peach.blender.org/about/) © 2008 Blender Foundation
  ([source image](https://studio.blender.org/files/public/thumbnail/92/96/9296b1255fff3ef0e25da43f70616349_m.webp)).
* [Sintel](https://durian.blender.org/about/) © 2010 Blender Foundation
  ([film still](https://commons.wikimedia.org/wiki/File:Sintel-screenshot-3.jpg)).
* [Big Buck Bunny poster](https://commons.wikimedia.org/wiki/File:Big_buck_bunny_poster_big.jpg)
  © 2008 Blender Institute / Blender Foundation, www.blender.org, CC BY 3.0.
* [Sintel poster](https://commons.wikimedia.org/wiki/File:Sintel_poster.jpg)
  © 2010 Blender Foundation, durian.blender.org, CC BY 3.0.
* [Spring poster](https://commons.wikimedia.org/wiki/File:Spring2019AlphaPosterBlender.jpg)
  © Blender Foundation, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
* [The Hitch-Hiker poster](https://commons.wikimedia.org/wiki/File:The_Hitch-Hiker_(1953_poster).jpeg)
  © 1953 RKO Radio Pictures Inc., scanned by Heritage Auctions. The U.S.
  public-domain poster appears with its U.S.-only Library of Congress edition.

The posters are resized and encoded as WebP for the shared UI.

The web build embeds Ubuntu Light. See the [font notices](../bluefin-universal/assets/legal/font-notices.txt).

* [Spring](https://commons.wikimedia.org/wiki/File:Spring_-_Blender_Open_Movie.webm)
  © Blender Foundation, directed by Andy Goralczyk, CC BY 4.0. The bundled
  [publisher thumbnail](https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a5/Spring_-_Blender_Open_Movie.webm/960px-Spring_-_Blender_Open_Movie.webm.jpg)
  is supplied by Wikimedia Commons.
* The two Pride and Prejudice audiobook covers are supplied by LibriVox
  volunteers and identified by its reviewed catalog as public domain in the
  United States. They appear only with the eligible audiobook work:
  [collaborative recording](https://archive.org/download/pride_and_prejudice_librivox/Pride_Prejudice_1104.jpg)
  and [solo recording](https://archive.org/download/solo_pride_librivox/Pride_Prejudice_Solo_1108.jpg).

Visible Blender Studio catalog cards fetch their own preview from
video.blender.org. Visible Project Gutenberg editions use covers from
www.gutenberg.org. Bluefin.mov fetches Gutenberg art by edition through
the same fixed catalog service as book text. Direct publisher requests
can reveal the viewer’s network address. They carry no library credentials.
The preview cache permits four simultaneous requests and clears when source
preferences change. Direct previews are limited to 1 MiB each. Shelf covers
use the lower limit described above. Cards without a usable image retain
their source or artist label.
