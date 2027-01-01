# Standalone browser device links

Connect opens the installation's own fin and one-use device code. It does not require a media-server account. The browser uses the shared `bluefin/device-link/2` state machine, strict mutually authenticated PQ TLS, and the trusted application's approved relay policy. Browsers use a registered relay for initial pairing. A paired browser can then [upgrade library traffic to a local data channel](browser-mesh.md). Native devices retain their direct-route option when a relay is unavailable.

The standalone identity and claim journal have a separate storage namespace from library accounts. Remembered devices use a non-extractable AES-GCM key in IndexedDB and an exclusive Web Lock for the lifetime of the stable endpoint. A second tab cannot take over that identity. The user can choose a temporary installation instead. Opening ordinary public catalog pages does not open this journal.

The journal keeps the exact request and peer identity. Bluefin saves the confirmed peer before sending the final acknowledgement. Closing the page stops the live connection. A saved browser profile can resume an unexpired invitation after a reload. Use **Revoke invitation** to retire an unused code. Existing links and library grants stay intact. Temporary profiles lose their links on reload.

Both people can return to Home while a first invitation waits for the other browser. Reopen the same profiles before expiry. An approved library can reconnect in the background during this wait. Each new library still requires explicit owner approval.

The DOM shell delegates invitation parsing, image decoding, QR rendering, key generation and transport to Rust. Camera/photo, image import and manual code entry all enter the same claim path. The separate library-account connection remains available in Connect.

The platform's exclusive-owner mechanism follows the [Web Locks specification](https://w3c.github.io/web-locks/). It uses conditional acquisition and never steals a live lock or substitutes an expiring timer lease for endpoint ownership.

## Choose who to link

**My device** creates a device link. It grants no library, computer or file access.
Under **Another person**, choose **Share access** by selecting a library, then
create a read-only invitation. Use a trusted owner profile with an eligible
library. Remote control requires separate approval on the computer.

The three digits locate the other screen. Compare all eight characters and
approve on both devices. Switching away from the browser declines the current
comparison. Each invitation allows five incoming attempts on the static player,
including connections that fail before review. The saved profile records attempts
before authentication and retires the locator before sending the private link.
If the code is unavailable, share the QR or link privately or issue a new code.

Older invitations with no saved attempt count keep their QR and link only.
Before rolling a browser back to a version without the attempt counter, finish
or revoke its active invitation. Older versions reject an unfamiliar journal
field while that counter remains saved.

## Share a collection from the browser

If the other screen already appears under **Connect → Linked devices**, use
that link. Compare the short device label with the recipient before sharing.
For a new link, both people confirm the matching numbers. **Device linked**
means that the two installations recognize each other. A 24-hour code sets
the time limit for accepting that invitation.

1. In the browser signed in to the library owner account, find the intended
   device and choose **Share**. A recently confirmed device appears first.
2. Select one movie, TV or music collection. Check the access level and choose
   **Confirm sharing**. A collection must be eligible under the current
   library policy. A missing collection or a changed account stops the grant.
3. On the trusted library host, match the displayed review ID, collection,
   recipient and permissions. Approve the request within two minutes.
   Keep both screens open while Connect retries. The recipient can open the
   library once it appears. A read-only viewer cannot invite another viewer.

| Access | What the recipient can do |
| --- | --- |
| Friend | Browse the selected collection, play media with server transcoding when permitted, submit requests through their own configured provider account, save private encrypted copies where managed storage is enabled and invite a read-only viewer of the same collection. |
| Read only | Browse the selected collection and directly play compatible files. No requests, transcoding, storage writes or further sharing. |

Neither choice gives Remote access, machine control or storage administration.
A friend’s invitation requires a separate review on the original host.
Withdrawing the friend’s access also ends that invitation and its active streams.
A previous browser invitation with an unfinished implicit offer can finish
linking without making a new grant. Use **Share** to choose the collection.

The request service needs its own mapping for the viewer. It applies the
configured approval, quota and download rules. Accepted titles appear in the
server administrator’s activity feed. A search or a replay of the same request
does not add activity. Downloads that populate the server library follow its
storage policy. For private encrypted copies the browser first checks for
space on the recipient’s own device or writable library. A sponsored space
is a fallback. A personal passkey can restore an existing saved viewer on
another installation. A separate invitation does not prove common ownership.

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
byte in bounded slices, and issues the existing `bluefin/peer-media/2` grant for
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

In Connect, choose one already linked device, select the library and
confirm sharing. Pairing leaves all resource permissions unchanged. Each
recipient needs a separate approval from the library owner. An introduction
can help route traffic. A guest cannot re-share that library.

For an unattended installation, select a non-administrator media account with
remote access in `BLUEFIN_LOCAL_CONNECT_MEDIA_ACCOUNT`. The installation
owner sends a JSON command to `BLUEFIN_LOCAL_CONNECT_SOCKET` and half-closes
the write side. Use `listLibraries` to list eligible movie, TV and music
collections. Choose one `folderId` and pass it to `grantLibrary` with the
original linked peer's `endpoint` byte array. The HTTP DeviceAccess preview
returns the same `libraries` choices. Approval accepts the same `folderId`.
Omitting it is allowed only with exactly one eligible choice. A legacy
blocked-folder policy must first be converted to an explicit allow list.
An empty selection, private photos, unknown collection types and unlisted
folders cannot be granted. Withdraw and reissue to change the selection.

The legacy `shareLibrary` alias performs the same scoped operation. Neither
command produces a device enrollment invitation. Automatic sharing is
disabled. Previously automatic recipients need individual approval unless
the operator reviews their existing shares before the schema 71 upgrade.

## Keep a known household connected during the schema 71 upgrade

An account passkey signs in its owner. A saved library contains a separate
sealed recovery record for a device grant. Revoking the grant also removes
that recovery record. The upgrade can preserve both when the operator
recognizes the entire current roster and approves its existing media scope.

Use the local tool **before** starting a newer server. Choose a server
release with the reviewed-share migration. Earlier releases cannot consume
the review. Keep a consistent backup of the database and instance configuration.
From the corresponding source tree, set `DB` to the local database path and
run these commands under the service account.

```sh
cargo build --locked -p ferrofin-db --example bluefin-share-review
review="${CARGO_TARGET_DIR:-target}/debug/examples/bluefin-share-review"
"$review" "$DB" --check
"$review" "$DB" --rehearse
```

Check the existing devices and their access in the owner's Connect settings.
The tool reports counts only. Rehearsal uses temporary disk space for a
private database copy and opens the migrated copy twice. If all existing
shares should continue, set `COUNT` to the reviewed active share count.
A person may have more than one share.

```sh
"$review" "$DB" --prepare "$COUNT"
"$review" "$DB" --check
```

Preparation records a digest of the current devices, grants, identities and
eligible collections in server metadata. It does not issue invitations,
modify sign-ins, change the live schema or enable automatic sharing.
A matching review is consumed once by the updated server at startup. A
changed roster or a failed validation rolls the transaction back. Recheck
before trying again. To discard a pending review, run
`"$review" "$DB" --cancel`. Without approval, the ordinary upgrade retires
incompatible shares. A completed revocation cannot be undone by this tool.

The retained list contains only the existing movie, TV and music collections
explicitly allowed for both accounts. Future collections need new approval.
Existing private viewers keep their profiles. On first authenticated use,
a link that previously used the library owner's profile receives an isolated
viewer. Owner history and personal settings stay with the owner. A dependent
viewer still needs its original parent. Normal expiration, withdrawal,
account policy and collection removal continue to apply. The migration grants
no new request, storage, sharing, Remote or machine privileges.

## Keep a known household connected during the schema 71 upgrade

An account passkey signs in its owner. A saved library contains a separate
sealed recovery record for a device grant. Revoking the grant also removes
that recovery record. The upgrade can preserve both when the operator
recognizes the entire current roster and approves its existing media scope.

Use the local tool **before** starting a newer server. Choose a server
release with the reviewed-share migration. Earlier releases cannot consume
the review. Keep a consistent backup of the database and instance configuration.
From the corresponding source tree, set `DB` to the local database path and
run these commands under the service account.

```sh
cargo build --locked -p ferrofin-db --example bluefin-share-review
review="${CARGO_TARGET_DIR:-target}/debug/examples/bluefin-share-review"
"$review" "$DB" --check
"$review" "$DB" --rehearse
```

Check the existing devices and their access in the owner's Connect settings.
The tool reports counts only. Rehearsal uses temporary disk space for a
private database copy and opens the migrated copy twice. If all existing
shares should continue, set `COUNT` to the reviewed active share count.
A person may have more than one share.

```sh
"$review" "$DB" --prepare "$COUNT"
"$review" "$DB" --check
```

Preparation records a digest of the current devices, grants, identities and
eligible collections in server metadata. It does not issue invitations,
modify sign-ins, change the live schema or enable automatic sharing.
A matching review is consumed once by the updated server at startup. A
changed roster or a failed validation rolls the transaction back. Recheck
before trying again. To discard a pending review, run
`"$review" "$DB" --cancel`. When live consumed shares need review, an absent review stops startup
before migration. Do not remove identity or grant rows to make startup succeed. A completed revocation cannot be undone by this tool.

The retained list contains only the existing movie, TV and music collections
explicitly allowed for both accounts. Future collections need new approval.
Existing private viewers keep their profiles. On first authenticated use,
a link that previously used the library owner's profile receives an isolated
viewer. Owner history and personal settings stay with the owner. A dependent
viewer still needs its original parent. Normal expiration, withdrawal,
account policy and collection removal continue to apply. The migration grants
no new request, storage, sharing, Remote or machine privileges.

A retained roster is a frozen compatibility scope. It cannot create a new
Connect member or serve as a new share. New selections still require exact
collection grants. Before adopting the signed listener, provision the
separate account and installation pins for each retained session. Verify
the viewer mapping and client support on an isolated copy. The application
does not issue or accept combined Friend privileges.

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
private control socket as library sharing. These commands apply to
library handoffs from that installation. Independent account logins keep
their own permissions.

| Command | Effect |
| --- | --- |
| `{"action":"status"}` | Check the linked peer list. New links have no resource permissions. |
| `directResources` with `enabled` set to true and an `endpoint` | Enable resources only for that direct handoff under the selected account's policy. The server rejects a request without a recipient. |
| `{"action":"directResources","enabled":false}` | Make linked grants read-only and clear individual overrides. |

For an individual direct grant, include the original 32-byte `endpoint`
array with `directResources`. The override remains subject to that account's
policy. Do not publish the status response, which can contain invitation
data. The setting cannot grant shell access, arbitrary file writes or an
unrestricted compute service.

A library owner can authorize several recipients independently. Only a
reviewed friend grant permits a single further level of read-only viewers. Changing the route preserves
those restrictions. Removing the original link withdraws its dependent
grants. An approval issued from a permitted account session records that
parent. Children expire no later than that session, and revoking the parent
blocks further access. Files already downloaded cannot be recalled.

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

**Add to storage group** groups direct devices for local resource controls.
This action leaves their accounts, profiles, watch histories and individual
library selections unchanged. The storage administrator must present a direct
session, a matching verified key and a current command signature for the
administrator verifier pinned independently by the operator. An introduction
never grants storage administration. Use separate account enrollment to add
a personal device.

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
only set inside the service. The check is read-only. The second command
issues a five-minute connection invitation. Keep it private. Enter the
invitation on the intended device, verify the link, choose one library by
number and type **SHARE** to approve it. Press Return to keep connectivity
alone. A second new peer cancels the grant. No owner profile, account
membership, remote control or private files are shared. A saved approval
can finish delivery after the other device reconnects.

Old `linkAccount` requests cannot promote a viewer. A user's passkey may
restore their own viewer within the same scope. Enrollment, storage policy
and library sharing are separate operations.
