# Standalone browser device links

Connect opens the installation's own fin and one-use device code. It does not require a media-server account. The browser uses the shared `bluefin/device-link/2` state machine, strict mutually authenticated PQ TLS, and the trusted application's approved relay policy. Browsers use a registered relay for initial pairing. A paired browser can then [upgrade library traffic to a local data channel](browser-mesh.md). Native devices retain their direct-route option when a relay is unavailable.

The standalone identity and claim journal have a separate storage namespace from library accounts. Remembered devices use a non-extractable AES-GCM key in IndexedDB and an exclusive Web Lock for the lifetime of the stable endpoint. A second tab cannot take over that identity. The user can choose a temporary installation instead. Opening ordinary public catalog pages does not open this journal.

Claim phases retain the exact request and peer identity. A confirmed peer is saved before the final acknowledgement. Interrupted requests remain resumable; an expired request can be explicitly cleared. Issuer codes are retired on page shutdown and are never restored as live codes after reload. Linked identities appear in the device list; each resource still requires its own explicit owner grant, and no library-account or onward-sharing authority is inferred.

The DOM shell delegates invitation parsing, image decoding, QR rendering, key generation and transport to Rust. Camera/photo, image import and manual code entry all enter the same claim path. The separate library-account connection remains available in Connect.

The platform's exclusive-owner mechanism follows the [Web Locks specification](https://w3c.github.io/web-locks/). It uses conditional acquisition and never steals a live lock or substitutes an expiring timer lease for endpoint ownership.

## Native desktop owner

The desktop fin and Connect button open the same standalone link flow. The large
fin creates a single-use code; the shared renderer draws its approved light or
dark QR. Manual codes, imported QR images, native file dialogs, clipboard copy,
and explicit PNG saving all use the same invitation. The fin returns after the
peer is durably saved and its final receipt is delivered. A pending claim has an
explicit resume action and retains its request ID across restart.

The desktop installation journal lives under the current user's Bluefin settings
in a separate `DeviceLinks` directory. On Unix the directory is mode 0700 and its
files mode 0600; Windows uses the current user's profile ACL. This is private file
storage, not a claim of hardware-backed encryption. A cross-process file lease
stays held until endpoint cleanup finishes. Each save creates a bounded, synced,
new revision atomically before the previous record is retired. A corrupt record,
changed revision, symlink, or simultaneous owner is refused without replacing the
identity. Only the current and previous committed records are retained.

Native package builders may supply `BLUEFIN_MESH_POLICY_JSON`, using the same
`{version:1, enabled:true, relays:[...]}` trusted policy as the browser. The public
default contains no relay and supports direct LAN links. Imported invitations
cannot add a relay to the policy. Cross-network/browser qualification must bind
its reviewed private relay policy to the package inputs.

Desktop linking does not grant account access or automatically share a library.
Resource sharing requires a separate explicit grant to the exact linked peer.

Validation required before release: compile native/default and wasm source,
execute the journal/QR regressions, and exercise two independent installations
through prepare, host save, confirmation, acknowledgement, app restart, expiry,
and duplicate-spend rejection. Real desktop file-dialog and keyboard/focus tests
must accompany the transport checks; source inspection is not runtime evidence.


## Explicit peer songs in the browser

In Standalone Connect, select a linked recipient and a local audio file, then
choose Share selected song. The browser verifies audio decoding, hashes every
byte in bounded slices, and issues the existing `bluefin/peer-media/1` grant for
only that file and recipient. The foreground grant lasts ten minutes and can be
revoked. Its BFM1 code interoperates with native clients. Possessing that code
without the selected device identity grants no read access.

A receiver previews the song and saved sender, then chooses Play. The shared Rust
transport delivers bounded range requests to the browser's normal audio player
through a window-bound service worker. No account, provider URL, bearer, server
media lease, or copied peer file enters this path. Stop, link removal and page
exit retire the owned transport. Uncertain cleanup blocks a successor.

The browser can retain multiple explicit outgoing song grants for different
linked recipients while playing one incoming song. Pairing, file sharing,
notifications and song transfers share the installation endpoint; opening a new
device link does not retire unrelated grants. Browsers require the installation's
approved HTTPS relay policy and service-worker support; a grant is never forwarded
over an HTTP proxy. Imported
bytes remain only in the selected local File; the receiver does not acquire an
independent ownership record or permission to share onward.

The native transport regressions, browser ownership fixtures, real Wasm build,
and actual two-device relay playback qualify different parts of this path.
Source presence alone does not establish playback on a particular device.

## Native desktop audio sharing

The desktop Connect panel has an explicit local-file picker and linked-recipient selector. It copies only that selected regular audio file into private, bounded custody, fingerprints all bytes, and performs a silent native decode check before creating a ten-minute grant. Embedded cover art does not disqualify an audio file. A recipient previews the exact saved sender and title before choosing Play. No account login or public catalog endpoint participates in this grant.

The native decoder reads an opaque loopback route. Each seek uses a separate framed peer connection on the same recipient endpoint; closing an abandoned range leaves sibling ranges intact. The route rejects credentials, foreign origins, extra URL inputs and multiple ranges. Stop, account transition, unlink, source replacement and process teardown close the affected grant or receiver route, and a successor decoder waits for retirement acknowledgement. Multiple outgoing grants can coexist with one foreground playback; received streams never become files eligible for onward sharing.

Private imported copies are removed after grant retirement. A later owner with the installation's exclusive file lease can recover bounded, exactly named copies left by an interrupted process while preserving substituted files and links. Neither source paths nor device secrets appear in sharing codes. Real native decoder, cross-device and UI qualification remain required for a release.

## Connected library device administration

After connecting a library account through Bluefin Connect, open **Connected
library device** from Connect or Connections to manage the library server's own
installation. The ordinary Connect panel continues to own the browser's separate
identity. Administrator access is required for the server panel.

Apple and Android expose the same server owner from their Connect screens. Their
`connectedLibraryDevice` operation accepts only the bounded device-management
command and uses the captured protected account. It has no caller-selected HTTP
method or path and refuses bearer-only or malformed mesh sessions before making
a request. Native response envelopes allow 16 MiB for this operation so a verified
4 MiB file and the bounded grant list fit together; other operations retain their
existing limits. The server applies its administrator and per-resource checks.

The server panel sends exact commands to `/Bluefin/Connect/Devices` through the
current authenticated PQ account connection. It captures that connection's
handle and account generation. Closing the panel, replacing the account, signing
out or retiring the page prevents delayed reads and selected-file preparation
from entering another account. There is no server-address input or alternate
HTTP transport for these controls.

The panel supports server-issued device codes, claims, resumed requests and
explicit link removal. An unconfirmed preparation can be canceled only when
the server reports that it is safe. A confirmed request awaiting its final
receipt remains resumable. Protocol controls use the same group, peer-status,
file-grant and revocation commands as the local application. Creating or editing
a notification group requires an explicit roster; pairing grants no resource
access and does not populate that roster automatically.

Importing a selected file sends at most 32 KiB of that file to the library
device's temporary owned store. Receiving a grant is limited to 4 MiB. Saving
the verified received result downloads those bytes to the controlling browser;
the action does not turn them into a server-owned source eligible for onward
sharing. Revoking a grant fences future reads; it cannot recall bytes already
received.

Closing this panel stops its presentation and polling, while the server's own
mesh services and approved groups keep running. Automatic status reads occur
only while the panel is visible, stop while an input is being edited, and pause
while a verified received file is held. **Refresh connected device** remains
available. This avoids repeatedly transferring a held file during ordinary
status updates.

The production controller and account-route tests cover explicit commands,
strict peer and protocol snapshots, permission denial, account replacement,
late file reads, panel closure and page retirement. Live NAS administration and
physical device exchanges require the separately qualified server transport
and installed application; the UI tests do not establish deployment.

## Sharing after pairing

In Connect, choose an already linked device and share the selected library.
**Share library automatically** is off by default and applies to the library
you enable it for. A Wi-Fi connection or an unsigned discovery result never
authorizes a grant. Existing sessions keep their own expiration and revocation
rules. Disabling the preference stops new automatic grants.

For an unattended installation, select a non-administrator media account with
remote access in `BLUEFIN_LOCAL_CONNECT_MEDIA_ACCOUNT`. The installation owner
can send one JSON command to `BLUEFIN_LOCAL_CONNECT_SOCKET` and half-close
the write side. Use `{"action":"autoShareLibrary","enabled":true}` to include
existing pins and new links, or set `enabled` to false to stop. The status
reply includes `autoShareLibrary`. For one saved link, use `grantLibrary`
with its original `endpoint` byte array. The legacy `shareLibrary` command
still creates an invitation for older integrations.

With network sharing enabled, a direct peer may introduce a device it is
paired with. Both endpoints must first verify the new contact over the mesh.
An introduced peer can receive a grant but cannot introduce further peers.
Removing the introducing link withdraws grants issued through it. Discovery
may need the introducing peer to be reachable once. Once enrolled, recipients
connect directly to the library and can reopen it without that peer.

## Download storage and permissions

On the website, choose **Connect settings → Storage** or **Settings → Sources →
Storage**. **Automatic** is the default for new downloads. An existing choice
of browser, linked library or file picker takes precedence. Adding your own
files from the browser keeps them local. Changing the download destination
leaves all existing copies where they are.

On desktop, open the details of a downloadable library title and choose
**Download**. In the Apple and Android music apps, choose **Download** for
a permitted track. On Apple TV, open the track details. **Save on this
device** explicitly requests a local copy for offline use. Download controls
depend on the source granting permission and the client supporting the file.

For each automatic save, Bluefin asks the account’s approved libraries which
ones can accept an encrypted download. Each library checks the live grant
before reporting usable space. It reports a broad indication of whether it
already holds media. This check sends no title or file data. A read-only
library, a full destination and a library that does not respond in time are
skipped. Bluefin compares remaining space, favoring established libraries
over similarly sized empty stores. If no suitable grant is available, the
copy stays on this device. The browser encrypts its local copy. The desktop
app exports a file to **Downloads/Bluefin**. Apple and Android use the
signed-in account’s offline audio cache. Local cache limits still apply.

For example, if A offers B storage and B shares A’s library with C, C can
read permitted media from A. C can save a private copy on B if B offers
storage. C needs a separate storage grant to write to A. A network hop or
a device name never counts as a grant. The same rules apply in reverse.
Grant checks continue through the transfer. A failed partial transfer stops
without replaying the file on a different host.

A linked save is encrypted on the sending device. It does not make the file
available offline. On the originating device, choose **Save on this device**
to retrieve it. Desktop verifies the linked copy when you choose **Download**
again and offers **Remove linked copy**. On Apple and Android, open
**Downloads** to manage saved tracks. **Remove both copies** deletes the
linked copy and the offline track. Keep the original files. A native
download needs the originating installation’s protected key and local
download record. Clearing app data can make that copy inaccessible.

On the web, open the destination library and choose **Storage → Your encrypted copies**
to copy a download back to the browser or delete it. The file picker exports
an unencrypted file. A .bf recovery file contains profile settings and
settled connections. Back up original media separately. Clearing site data
removes browser copies.

**Settings → Sources → Request website** accepts a personal HTTPS base URL.
Only an explicit click opens the corresponding movie or show by TMDB ID.
Sign in on that service. In-app requests use the linked library's integration
and account permissions. Requests and recordings run on that installation
and follow its configured storage paths and limits.

## Resource policy for an unattended installation

For a library with managed storage, mount a private, writable directory
outside all scanned media folders. Point `BLUEFIN_MANAGED_STORAGE` at it.
The host’s existing `policy.json` binds the account and owner verifier.
Set `quota` to a byte count or explicitly set `"quota": "unlimited"` to use
the pool’s available space without a Bluefin byte or file count limit.
A lower `download-limit` file still takes precedence. Uncapped storage
continues to enforce signed account permissions and filesystem limits.
Only the operator can opt in to uncapped storage.

The local OS owner can send the following JSON commands through the same
private control socket as automatic sharing. These commands apply to
library handoffs from that installation. Independent account logins keep
their own permissions.

| Command | Effect |
| --- | --- |
| `{"action":"status"}` | Check the global `directResources` setting. The default is off. |
| `{"action":"directResources","enabled":true}` | Allow existing and future direct recipients to use the selected non-admin account's permitted operations. Automatic sharing must already be enabled for that account. |
| `{"action":"directResources","enabled":false}` | Make linked grants read-only and clear individual overrides. |

For an individual direct grant, include the original 32-byte `endpoint`
array with `directResources`. The override remains subject to that account's
policy. Do not publish the status response, which can contain invitation
data. The setting cannot grant shell access, arbitrary file writes or an
unrestricted compute service.

In an A–B–C chain, A and C may each offer B different rights. A library
introduced through B allows browsing and direct playback of permitted
files. It does not let the recipient issue requests, manage recordings,
transcode media or extend those privileges again. Direct transport to
the library leaves those restrictions in force.

Removing the original link withdraws its dependent grants. When B removes
C, A needs a fresh authenticated roster from B or a withdrawal to learn
about the change. A missing report, an expired roster or a roster at the
protocol limit is inconclusive. Approval through a linked account session
records that parent on new grants. Revoking the parent also revokes those
grants. Files already downloaded outside Bluefin cannot be recalled.

Passkey recovery restores an existing, sealed library session when available.
Device names, relay addresses and referral paths do not prove common ownership.
Forwarding protects the payload. A transport peer may observe network
addresses, packet sizes and timing.

## Personal accounts and shared libraries

Unlock Bluefin with your own passkey. Use **Use existing passkey** on another
browser to restore a saved library. A personal device can also sign in through
the account approval flow. Sharing a library gives a different person their own
viewer. The library can authorize requests and encrypted storage separately.
Removing a link withdraws that route to the library.

On an owner-managed library, use **Connect settings → Access → Mark as my device**
only for your own directly linked hardware. This gives the device access to your
history, Continue Watching, favorites and preferences. Share the library with
friends without marking their devices as yours. A browser that already has
another passkey cannot be moved into your account with this switch.

An owner can connect a browser through another device. When its sealed
library connection and verified passkey both match the library owner, it
uses the owner's permissions on that host. The introducing device still
has to be linked, and disabling resources or withdrawing access still takes
effect. A different passkey keeps its own profile. Forwarding an invitation
does not forward owner privileges.

On Apple devices, an update checks for the same saved connection under the
original app identifier. It keeps the device key and pending sign-outs
together. It does not enroll a new device or copy private keys.

Each host stores its own viewing and request records. Restoring a sealed session
or proving the same passkey on another approved link to that host reopens the
personal viewer. This does not copy media, browser-only files or history between
independent servers. Existing mixed history stays with its original account.

### First sign-in for a headless library

On a Unix installation configured with the private Connect socket and a
non-administrator media account described above, run the following from the
Bluefin checkout as the service user. Python 3 is required.

```sh
python3 scripts/bluefin-link-account.py --check
python3 scripts/bluefin-link-account.py
```

Use `--socket` with the service's socket path if the environment variable is
only set inside the service. The check is read-only. The second command issues
a five-minute library invitation. Keep it private. Open **Connect** in your
unlocked browser, enter the invitation, open the library and choose **Connect
settings**. Confirm **LINK** in the terminal only if you just connected that
browser. Reopen the library to load your profile. If you stop before confirming,
remove the device in Connect to withdraw any library access already granted.

First-time enrollment needs a fresh direct connection and a signed account
check. It cannot replace an existing account or transfer a viewer's history.
The installer contains no account credentials. Your passkey stays with your
authenticator.
