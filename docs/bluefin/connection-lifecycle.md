# Bluefin Connect: one connection, durable completion

This is the product contract for every supported Bluefin client and library host.
Device models, account names, host addresses and a particular home network are
not part of this contract.

## User journey

1. Choose **Connect a device** once, using a QR code, a private invitation link or a
   private connection code.
2. Confirm the intended device and the access being granted. A confirmed pairing
   creates reciprocal device records.
3. A device already authorized for a library automatically offers that library's
   pinned server route. Its existing authority approves the new device's own
   enrollment key. The new device does not copy the first device's session.
4. The new device connects directly to the library host, verifies an ordinary
   authenticated library request, and adds the library to the user's collection.
5. Show **Library ready** only after that verification. The intermediary device
   is then unnecessary for browsing or playback.

The normal authorized flow requires no second scan, reverse pairing, pasted
server address or repeated library approval. Sharing still obeys the account's
permissions: possession of a peer connection alone cannot grant an unrelated
account, a revoked library or permissions the existing device lacks. Multiple
sources referring to the same library identity must not produce duplicate
library entries.

## App and screen independence

Connection work belongs to durable application and server services. A screen
subscribes to progress; it does not own the transaction. Navigating away,
locking the device, backgrounding the app, closing a window, losing the network
or restarting a process must not discard an acknowledged request or approval.

Persist the request identity, protected device key, pinned library identity and
next step before a network effect. A retry reuses those values. Once a server
has committed approval, it can finish its part while the receiving device is
offline. On its next permitted execution, the receiver collects the same result
automatically, from any screen.

Use the platform's background scheduling APIs where available and resume on
startup, foreground transition and network recovery. Do not equate a running
in-process task with guaranteed execution while the app is suspended. A browser
tab or a force-quit mobile app cannot promise arbitrary background networking.
That limitation must delay delivery, not lose approval or require the person to
repeat the connection. Push notifications may accelerate delivery but must not
be required for correctness.

An unapproved code expires after its short invitation window. Approved delivery
has a separate retention window aligned with the device session lifetime.
Expiration of the displayed code after approval must not cause reapproval.
Explicit disconnect, account policy changes and revocation remain authoritative.

## Progress throughout the app

Provide an observable, persistent status on the Connect page and an unobtrusive
app-level location. Reopening the app reads current saved and server state.

| State | User-facing message | Behavior |
| --- | --- | --- |
| Request saved | Connecting your device… | Save before transmission. |
| Devices linked | Adding your libraries… | Begin automatic library handoff. |
| Authorization pending | Waiting for library approval… | Retry the same request; do not issue another code. |
| Server approved | Connecting to your library… | Receiver contacts the library directly. |
| Library verified | Library ready | Open the library; clear completed progress. |
| Network unavailable | Saved. Waiting for a connection. | Retry automatically with bounded backoff. |
| Library host unavailable | Saved. Waiting for your library. | Preserve approval and report the last successful step. |
| Unapproved code expired | This code expired. Create a new code. | Replace only the unapproved attempt. |
| Access removed | Library access was removed. | Stop retries; do not recreate the revoked grant. |
| Unsupported peer | This device needs an update to add libraries automatically. | Preserve the confirmed peer and explain the needed action. |

Show the library and device names when known. Do not show secret payloads,
session tokens or internal protocol steps in ordinary UI. Do not show a made-up
percentage. Transient errors have a useful description and automatic retry;
terminal errors have a specific next action. Status changes from stale workers
must not overwrite a replacement account or a newer connection attempt.

## Private codes and nearby discovery

A device invitation shows six letters and numbers in two groups of three.
The dash is automatic. This code is a public address for a temporary iroh
listener. Both people check the same live comparison before the invitation
is released. Bluetooth uses this public address. Older eight-character
locators are accepted for compatibility. Library approval remains separate.

On Apple devices, **Copy for Bluefin** puts the private invitation on the
local clipboard. The private value travels in the URL fragment. The
receiving browser clears launch fragments and asks the user to connect.
After paste, the browser displays only the six-character locator derived
from the invitation. Editing that field discards the private payload.
The protected journal saves the request before network contact. After
confirmation the peer record survives disconnection and app restart.
A QR or private link also works between devices. Keep these private.
The standard build has no shared device directory or central pairing records.

**Invite through selected library** authorizes a new enrollment at the
connected library. After issuance, the library can complete it without
the phone. This creates an independent library session using the receiving
device’s key. It does not grant the recipient access to every device in
the network. Mutual contacts can introduce peers. Each participant still
verifies the introduction and each shared library checks its own grant.

An existing private 26-character invitation code can still be pasted. Keep
the code and its request identifier in protected local storage. Never
include it in public status, Bluetooth advertisements, logs or analytics.
A recipient can cancel a lookup or a request still in preparation, even
after reloading the browser. Cancel stops the current lookup or prepare
exchange and removes that pending entry from the encrypted journal.
Closing the dialog keeps the request. Check connection wakes the existing
request without sending a second claim. Once confirmation has started,
retain the receipt and its original delivery window.

After accepting a private invitation the Connect screens can close. The
devices need a period of shared network reachability before expiry. A
suspended app resumes when the OS permits it or the user reopens it. A
closed browser resumes when the same profile is unlocked.

## Protocol and durable ownership

The existing reciprocal device protocol remains strict. Confirmed peers exchange
library routes on a separate versioned library-link service. Each route binds a
server identity and account; an independent enrollment-key proof binds both
paired devices to the exact server registration. Transport discovery cannot
widen the application's relay policy or replace certificate pins.

The library server keeps pending and approved requests in persistent storage.
Approval does not require the receiver's listener to be open. Resolve uses the
same authenticated recipient key; issuance and its replay receipt commit in one
transaction. A repeated resolve returns the same session outcome. Server restart
must preserve pending and approved state while preventing a retired process
from issuing new outcomes.

Receivers check the NAS mailbox before waiting for the intermediary device.
After approval reaches the NAS, losing or closing the intermediary must not
block enrollment. A peer-notice acknowledgement means durable delivery only;
it is not evidence of library authorization or readiness.

Cleanup itself must survive cancellation: transferring cleanup to an owned
task precedes the first suspension point. Retiring one service cannot close
another live service sharing the installation transport.

## Acceptance scenarios

- New device pairs with an already authorized device once and reaches the same
  library directly with a distinct device key and session.
- The authorizing device exits after server approval; the new device still
  completes a real authenticated library request.
- Either user leaves Connect, backgrounds the app, closes the window, restarts,
  or loses network at every durable boundary. Completion resumes without a new
  pairing, duplicate peer, duplicate library or duplicate session.
- A connection waiting more than the former approximately three-minute polling
  window continues observing until completion or actual protocol expiry.
- An approval survives server restart and overnight receiver suspension, even
  after the original unapproved-code deadline.
- A lost registration, approval or resolve response is replayed with the same
  identifiers and yields the original result.
- A wrong recipient key, wrong account, unconfirmed peer, changed pin, revoked
  session, revoked account or stale application owner fails without widening
  access.
- A session/receipt transaction failure leaves no partially issued session and
  the same request can safely retry.
- Cancelling a close future still closes the final installation; cancelling one
  protocol's close leaves sibling protocols usable.
- Each supported platform has its application lifecycle worker and progress UI
  exercised. Passing shared Rust tests does not by itself qualify an unbuilt
  native app, browser bundle or television package.

## Platform references

- [Apple background execution strategies](https://developer.apple.com/documentation/backgroundtasks/choosing-background-strategies-for-your-app)
- [Apple background task expiration](https://developer.apple.com/documentation/UIKit/UIApplication/beginbackgroundtask%28expirationhandler%3A%29)
- [Android persistent work](https://developer.android.com/develop/background-work/background-tasks/persistent)
