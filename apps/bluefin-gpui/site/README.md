# Static Bluefin

Build from a clean checkout using the GPUI web prerequisites with Node.js 22 or later and Python 3.
The output includes a same-origin source download with the client build inputs.
Only tracked paths from the release checkout go in this archive. Check new files
are tracked before packaging. A source download can also be rebuilt without Git.

```sh
cd apps/bluefin-gpui
./build-web.sh /tmp/bluefin-static --static-site
node tests/static-browser.mjs /tmp/bluefin-static
node tests/startup-recovery.mjs /tmp/bluefin-static
```

The integration test requires Playwright and Chromium. It intercepts the official
origin locally and uses a virtual authenticator. No outside credentials are used.
The test rejects third-party traffic at startup, exercises cancellation, creates a
passkey, renders the GPUI canvas, saves a preference, locks and reopens the
profile, and verifies rejection of tampered ciphertext.

The static player uses browser passkeys and has no dependency on Apple
signing or an Apple account. Packaging drops WebAssembly debug names and
producer metadata and verifies the compressed player. Compare the byte
counts of `bluefin.wasm.bin` and its decompressed module separately.
The source archive is only transferred when requested.
Set `BLUEFIN_GZIP` to an optional build-time executable that reads the
module on standard input and writes gzip to standard output. For example,
a wrapper can run `libdeflate-gzip -12 -c`. Packaging checks the decoded
bytes against the original module before writing the release.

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

The entry screen supports an install prompt when the browser provides one.
On iPhone and iPad, Add to Home Screen explains the Safari Share action.
The adaptive SVG favicon, plain SVG mark and maskable PNGs share a vector
outline. Home-screen caches can keep the icon selected at installation.
The browser follows changes to the system motion preference during a session.
Rendering follows the browser’s animation callbacks. A visible canvas keeps
the same device-pixel density during a gesture and at rest, subject to the
device’s texture limits. GPUI uses wgpu with WebGPU when the browser supplies
an adapter that it does not flag as a fallback. If WebGPU is unavailable,
the app tries WebGL 2 with the browser's performance-caveat check. A reported
software WebGPU adapter or unavailable GPU path selects a Rust Canvas 2D
renderer with cached glyph masks and images. The browser decides how to
accelerate that canvas. No adapter information is stored or sent.

## Opening a profile

After the passkey unlocks the profile, the browser verifies the size and
SHA-256 of the compressed public player before decoding it. A single Cache
Storage entry can hold the verified player between visits. Every read checks
the current build digest again. Private preferences, library data and keys
stay out of that cache. Cache access is optional.

The download meter counts received bytes. After 12 seconds without data the
app retries once. Streaming compilation can fall back to buffered compilation
before starting the app. Once started, the site waits for the GPUI canvas
and keyboard input. A failed download can be retried in place. After a failed
initialization, reload to get a fresh WebAssembly instance. Keep site data
intact to retain the enrolled profile and library grants.

The recovery test exercises a stalled response, an unavailable cache, damaged
assets, stalled compilation, an unresponsive runtime, and preference recovery.

## Browse, availability and requests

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
have no resume point. Video uses native browser controls and requests full
screen where supported. Browsers can keep playback on the page instead.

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

- The passkey unlocks encrypted preferences for this browser profile. There is
  no hosted user directory, password reset or central passkey verifier. The
  browser needs WebAuthn with PRF support and user verification. A passkey
  manager can sync a credential independently. Clearing site data or losing
  the passkey can permanently remove access to saved preferences.
- The origin holds the credential ID, random salt, nonce and AES-GCM
  ciphertext. A fresh HKDF-derived, non-exportable key is held in memory
  while unlocked. The profile does not protect against hostile scripts running
  in this origin or someone with access to the unlocked browser.
- Reload or choose Settings → Lock Bluefin to require the passkey again.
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

## Checking the hosted app

After unlocking, open **bluefin Connect** from Home. Either browser can
choose **Show my QR code**. A fresh profile can generate its own single-use
invitation offline. The default expiry is 30 minutes. Share it privately.

- **Short code**. Type or paste the eight characters on the other screen and
  select **Connect**. Keep Connect open and online on both devices. Only
  choose **They match** if the second set of characters matches on both
  screens. The short code locates a temporary iroh listener. Both approvals
  are required to deliver the invitation over that specific connection.
- **Image**. Use **Save QR** to download the PNG. Select **Open QR image**
  on the other browser, choose the image, then select **Connect**. You can
  also drop or paste an image. The browser reads the image locally.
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
