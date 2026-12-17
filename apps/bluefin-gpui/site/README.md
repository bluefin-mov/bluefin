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

The entry screen supports an install prompt when the browser provides one.
On iPhone and iPad, Add to Home Screen explains the Safari Share action.
The adaptive SVG favicon, plain SVG mark and maskable PNGs share a vector
outline. Home-screen caches can keep the icon selected at installation.
The browser follows changes to the system motion preference during a session.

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
play supported directory podcast episodes from public HTTPS enclosures.
The browser omits credentials, and playback requires the publisher to
permit cross-origin access and the browser to support the format.

## Hosting

Upload the **contents** of the generated directory as Cloudflare Workers Static
Assets. Use the custom domain `bluefin.mov`. The domain and scheme are part of
the passkey identity. Local development is also allowed on localhost. Leave
the admin feature disabled. No Worker script, database, secrets, bindings,
server-side rendering, injected analytics or function routes are required.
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

The static build has no preconfigured library or private invitation directory.
After unlocking, use the plus button to open files in this tab. Open
**bluefin Connect → Show my QR code** on either device. The QR and a grouped
26-character code are created locally from one invitation, even when offline.
They expire after 30 minutes by default. Keep them private. On the other
device, scan the QR, open the invitation link, or select **Enter code or link**,
enter the groups and select **Connect**. The grouped code uses authenticated
peer lookup through the app relays. It needs no central directory.

Both apps need to be online together briefly to exchange receipts. You can
leave the Connect screen. If a browser closes mid-pairing, reopen it and unlock
the same profile before expiry. Once the owner authorizes a library, each
device receives its own session and connects to that library independently.
A peer link alone grants no account access. When a remembered grant is
available, bluefin verifies the selected account with its host.
The local encrypted Connect stores are scoped to this browser profile.
A synced passkey by itself cannot recover another device's private grants.

The [navigation inventory](../NAVIGATION.md) maps shared screens and actions.
Run `node tests/media-matrix.mjs /tmp/bluefin-static` with Playwright and
Chromium for the opt-in publisher checks. This test contacts public services.
Schedule gaps, geographic restrictions, codecs and catalog ordering can
change independently of a release. Test the first program and the first
station separately if a channel currently has no listing.


### Two-browser pairing checks

Run `node tests/standalone-connect.mjs /tmp/bluefin-static` with Playwright
and zxing-wasm installed. Add `--manual` to exercise the code field and the
Connect button. Substitute `--live` for the directory to check production.
The test uses isolated virtual passkeys. It disables the network during issue,
decodes the displayed QR, checks recovery after reload and confirms reciprocal
receipts with zero linked libraries. It never prints the code.
