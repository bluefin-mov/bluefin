# Bluefin identity and Connect

See the [security checklist and migration guide](bluefin/connect-security.md)
for protocol versions, key backup, explicit shares, recovery and the remaining
platform integration work. The existing installation key authenticates this
installation. The new native membership API keeps account ownership separate.

Bluefin Connect uses a key created and retained by the Bluefin app. It creates
the key automatically when needed and reuses that installation identity.
Creating the key is part of Connect, with no separate credential setup screen.

A code or QR supplies the destination and cryptographic pins. The person
connecting does not enter a NAS URL. Enrollment, approval delivery, account
requests and media use their authenticated post-quantum iroh channels.
A network change cannot replace the saved NAS identity, account binding,
device key or independently approved relay policy.

## Connect an existing library

A connected owner shares a short-lived, single-use connection code. The
receiving app saves its installation key and exact enrollment before sending
the request, proves possession of that key to the pinned NAS, and saves the
resulting key-bound session before activating the library.

The normal code has explicit device_connect intent and a five-minute maximum
lifetime. Older login and signup codes keep their original meaning. They
must not be reinterpreted as permission to enroll a key. A fresh legacy code
requires a current Bluefin Connect code.

A receiving TV can instead show a BR2 request. A connected app or NAS account
page reviews the device name and asks its owner to approve it. The approval
returns over a separate PQ iroh service. No second return code is needed.

BR2 is an initial pairing capability. An unpaired receiver does not yet know
which NAS/account will approve it. A holder of its QR can offer that holder's
account. The receiver reserves the first authenticated sender and exact
payload and rejects replacements. Enrollment still needs that NAS's real
stored owner grant. A competing offer cannot silently replace an existing
account, pinned NAS or reserved approval.

## Identity custody

The installation identity is separate from account sessions, connection
attempts and peer-media identities. Cancelling an attempt or removing an
account does not delete it. Each attempt receives independent operation IDs.

The shared identity uses ML-DSA for device proof. Iroh routing identities and
temporary approval-return identities have separate purposes. Return identities
are derived with a separate domain and per-request nonce; creating a listener
does not replace account or peer endpoints.

Apple stores the key in Bluefin's nonsynchronizing, device-only Keychain
record. Android uses a separate app-private record encrypted by Android
Keystore. Desktop and browser clients keep an independent installation key
in application-owned storage. Qualify the actual platform storage and package.

The normal flow does not open Apple Passwords, AuthenticationServices,
Android Credential Manager, Windows WebAuthn or the Linux Credential portal.
It needs no WebAuthn RP domain or Associated Domains entitlement. Ordinary
application signing and installation requirements still apply.

## Approval and recovery

A receiver saves its exact request and nonce before showing the QR. The
return exchange binds the canonical BR2 hash, delivery ID, canonical approval
hash, receiver fingerprint, sender identities, intent and original deadline.

DeviceApproval grants authorize an installation key and account. The return
exchange commits to BR2; the grant itself does not commit to its request hash.
An authorized owner may deliver a still-valid same-key grant into another
request from that same installation if its original deadline fits. That
cannot authorize a different installation key or account.

The exact enrollment is saved before the receiver acknowledges persistence.
A persisted or acknowledged return receipt proves a durable save, not a
completed account connection. The NAS page reports completion only when the
invitation is used.

Senders retry one request, delivery ID and approval code. A timeout cannot
create a replacement grant. Retries keep the original expiry. Native/browser
journal owners preserve resumable work across presentation retirement. The
NAS account page retains delivery retries for its current signed-in page.

A lost enrollment reply may conceal an existing session. Generic Used,
expiry, network loss or unknown replies cannot erase that request.
DeviceEnrollResolve reconciles the exact saved operation without minting a
new session. It returns an existing valid receipt or a typed no-grant result
bound to the request, invitation and authenticated key. Resolution is
serialized against grant creation. Only a verified terminal result permits
retirement. Cancellation resolves rather than enrolling a new session just
to cancel it.

Listener expiry does not erase an independently saved enrollment or receipt.
Cancellation is saved before listener retirement; cleanup failure remains
retryable. Prepared legacy Finish and revocation records remain recoverable.

## NAS configuration

Built-in-key Connect can start without a published web URL or a legacy
WebAuthn configuration. When no eligible HTTPS origin is configured, the NAS
derives a stable internal API origin from its pinned server identity. That
origin is routing metadata: native requests use its path through the
authenticated PQ connection. It is never offered as a browser launch URL.

A native-only invitation supplies its exact `bluefin://connect/<code>` app
link and QR. The response includes `webLink` only when a real web launch has
been configured. Clients validate every supplied launch link against the
invitation code. Optional legacy ceremonies report unavailable when their
provider is absent; that cannot turn a Login or Signup invitation into a
device-key enrollment grant.

## Network behavior

Recovery keeps the original identity, pins and relay policy. Allowed relays
provide a route when direct connectivity changes. A direct-only configuration
has no relay fallback, and an invitation cannot add one.

Network changes and foreground resumption notify existing endpoints.
Transient failures use bounded retry. Security failures cannot trigger a
weaker transport or HTTP bearer-session fallback. Mutating application
requests are not automatically replayed after an uncertain reply.

The OS can suspend an app, and a network can block every permitted route.
Recovery resumes when execution and a route return. No implementation can
keep a socket continuously connected while execution is suspended or its NAS
is unreachable.

## Owner approval and storage

In the browser, open **Settings → Sources → Storage** while the linked
library is selected. Downloads start on this device by default. Choosing
the encrypted linked destination pins this preference to the library and
account. If that library disconnects, select another destination explicitly.
Keep the original files and a protected profile backup. A .bf profile does
not include media. Copying a remote download back to the browser requires
the profile key that encrypted it.

On a linked iPhone or Apple TV, open Connect management and choose **Check
ownership and storage**. Compare the 12 characters with the device listed
in the owner's browser. Use **Mark as my device** only on a match. This
associates the current authenticated grant with the passkey owner group.
It preserves the installation key and does not transfer a passkey or give
the enrolled device administrative rights. Removing group membership keeps
the existing resource setting. To withdraw write access, select **Make
read only**. To end library access, revoke the link separately. A new
registration requires new owner approval.

Operators can enable managed downloads by providing a private, absolute
directory in BLUEFIN_MANAGED_STORAGE. The service needs write access there.
The operator provisions policy.json locally with three fields.

| Field | Meaning |
| --- | --- |
| account | UUID of the non-administrator library account |
| verifier | Lowercase hexadecimal public verifier of the explicitly verified owner registration in BluefinPasskeyLibraries |
| quota | Maximum aggregate bytes for encrypted downloads and their indexes, at least 1,048,604 |

Confirm the registration out of band before pinning it. A matching account,
a saved connection, or knowledge of this verifier alone cannot authorize
owner commands. The owner must prove possession over the active bound
session. The browser can lower the working limit and restore it up to the
operator ceiling. Lowering it never deletes existing data. Each writer has
a separate namespace with up to 128 copies including unfinished transfers.
Existing media, recordings, and separately authenticated account sessions
have their own policies. Resource controls apply to Connect handoffs.
Introduced viewers cannot gain resource access by changing routes.

## Routing and verification

When an authenticated library connection is needed, Bluefin gives the direct
route a short head start, then tries linked peers. Each intermediary chooses
from its own authenticated links and locally configured library routes.
Forwarding does not create library grants. A per-attempt identifier, duplicate
suppression, a shared budget of 64 relay attempts per first-hop search and
a timeout bound the search even in cyclic networks. The inner library channel
remains encrypted. Network neighbors may see each other's transport addresses
and timing. A route can only work while a path to the library exists.

Run the static mesh handoff fixture with BLUEFIN_TEST_STORAGE=1 alongside
the explicit sharing, forwarding, roster and future-link checks. It uses
temporary accounts and a private download directory. Confirm that changing
owner group permissions updates the active device, reads remain scoped,
and passkey recovery and playback still succeed after the first hop closes.

## Compatibility and release checks

Optional legacy WebAuthn code remains for existing protocol records and
compatibility tooling. It is not the primary Connect flow. See the
[legacy distribution reference](NATIVE_PASSKEY_DEPLOYMENT.md).

The current owner-issued flow connects existing accounts. TODO: implement
and qualify new-account creation using Bluefin identity keys before exposing
that signup action. The primary Connect UI does not offer legacy Signup as
if it were built-in-key signup.

Require source-matched protocol, storage, cancellation and recovery tests,
then actual package and device checks. Unit/simulator results do not establish
a physical phone/TV/NAS connection, vendor-TV support or audible music playback.
The Apple Music downloaded-library path uses MusicKit on the authorized
Apple device. It does not forward protected tracks or music credentials
through the NAS.
