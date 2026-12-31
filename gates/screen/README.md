# Screen admission proofs

Run the gate with the pinned playback proof environment and a new external
receipt file.

```sh
python3 -B gates/screen/verify.py --out "$RUN/screen.json"
```

The existing screen room proofs check one transport attempt, bounded signaling
and one description in each direction. Only the transport result is abstracted.
The native runtime tests exercise concurrent scheduling separately.

The linked screen harness imports the complete production `linked_screen.rs`
module. It checks arbitrary 32-byte device IDs and certificate pins, both roles,
and active and inactive relationships. A selection rejects zero IDs and pins.
Admission must match both reviewed values exactly and preserve its role.
A grant checks those same values for every use. Revocation is terminal and
idempotent, including when the relationship later reports active again.

Selection admission consumes the selection even when it denies the request.
The production values expose neither Clone nor Debug, and their fields are
private. Compiler misuse checks should accompany integration to confirm that
callers cannot replay, clone, construct, or debug-format these values.

The grant's `current` method is a read-only observation of the current
relationship. Callers must revoke before unlink, route retirement or connection
replacement. Calling `current(..., false)` alone does not revoke a grant.
The application must obtain the current relationship, validate the actual
transport's identity and certificate, and check browser capture consent before
sharing. The proof does not establish authenticity of those arguments, network
or certificate validation, OS screen permissions, caller scheduling, or the
entire application. It does not prove a second arbitrary selection cannot be
created by a caller. It proves that one reviewed selection has one consuming
admission and its grant cannot silently switch device, pin or role.

The driver binds all production and harness inputs and checks required cover
counts. Each injected defect must fail its named assertion. Optional archive
validation requires the same covered files in the distributed source.

## Personal passkey admission

Connect linkage is transport selection only. The production LinkedAuthorization
state requires complementary successful personal passkey proofs in the prescribed
order. The proof driver imports that exact state and its methods. A base and
arbitrary-step check establish the state invariant across finite sequences.
Wrong, missing, duplicate or reordered proof outcomes close admission. Closed
admission cannot become ready. A linked device and a single proof each leave
admission unready.

The driver also checks the actual channel construction follows passkey
readiness, TLS binding is supplied to the proof context, and the constant-time
remote comparison feeds the state. The receipt also binds the device journal owner, typed browser bridge,
passkey vault and media adapter to the checked source. These checks inspect
wiring. They do not prove WebAuthn, the browser or the cryptographic primitives.
A locked callback must supply no proof. Native authentication tests exercise
the missing and mismatched cases.

LinkedScreen retains a terminal retirement flag into the established channel.
The callback predicate proof uses the actual production expression and checks
it rejects a retired flag. Source checks require both producer and consumer
to observe that predicate before dispatch. This does not interrupt a callback
already admitted or executing when another thread begins closing the route.

## Bluefin commands

The command harness checks the production parser over all command bytes in
both directions, before and after the media header. A viewer may send only
Home, Movies, Series, Music or Play / Pause. A host may acknowledge or decline these
commands. Neither message grants screen capture or desktop input. These checks
cover frame admission. Runtime tests separately exercise the saved peer
listener, passkey denial and disconnect. GPUI dispatch, scheduling and OS
effects remain outside this proof.

## Consented desktop input

The native input proof imports the complete production protocol.rs. It checks
all byte values in frames of zero through eight bytes against an independent
format specification. Accepted frames have exact widths of one, two, three or
five bytes, bounded keyboard usages, three buttons, binary edge states,
normalized coordinates and nonzero bounded wheel movement. It includes malformed
and oversized cases. Browser and native-messaging bounds limit the runtime
input before parsing; the proof does not quantify arbitrary-sized allocations.

The private held-state harness is appended only in the proof build. It checks
an arbitrary four-word key set and button byte. A valid edge changes only its
own bit. Duplicate down and unmatched up are rejected, unrelated inputs remain
unchanged, non-edge messages cannot create held state, and release empties the
entire set. Constructor and transition checks can be used across finite event
sequences. This models the state bookkeeping, not success of an OS dispatch.
The host's release-on-failure and Drop paths have separate native tests.

Source checks require default view-only behavior, an explicit control checkbox,
a full live monitor, local native approval and a current Rust permit before
input. The host alone creates one ordered reliable channel after that approval.
Both frame directions check a Weak route permit and decode through the shared
protocol. The optional Chromium extension is bound to the top-level first-party
origin and uses nativeMessaging, with one locally approved bounded session.
The host reads only framed stdin and writes stdout replies. It exposes no
additional input listener. All these implementation files are bound in the
receipt. Their source checks complement browser and native runtime tests;
they do not prove browser APIs, native consent dialogs, OS scheduling, display
configuration or physical input delivery.

## Desktop display selection

The monitor harness uses the production Bounds and select implementation.
It checks zero, one or two outputs with arbitrary valid 32-bit coordinates
and sizes. A supplied selection must match an active rectangle exactly.
Overlapping outputs are refused. Without a selection only one output at
the origin can be used. Five cover points include a negative origin,
overlap, stale selection, the implicit single output and an empty layout.
Two negative checks remove monitor membership and overlap rejection.

The receipt binds the desktop app, native helper and Wayland portal adapter
sources. The monitor proof does not cover OS metadata accuracy, larger
layouts, permission dialogs, JavaScript execution or input delivery.

Protocol v4 checks the complete two-byte device introduction domain. Discovery
cannot decode as a request for live media. The media model distinguishes app
pictures from desktop pictures. Even after a valid app key frame, the desktop
grant has to clear picture readiness before input can be accepted. The gate
also checks the source integration of journal retirement, monitor selection,
ownership and both deadlines. These source checks do not model JavaScript
timers, OS permission dialogs, keyboard focus or device behavior.

## Native AVC

The native harness imports the actual transition code and maximum outstanding
count from the native AVC module. From every valid combination of approval,
picture timestamp and outstanding count it checks the accepted direction,
first keyframe, strictly increasing subsequent timestamps, four-frame maximum,
earned receipts and exact state after acceptance or rejection. The three
negative checks remove the display prerequisite, weaken picture sequencing
and accept a receipt in either direction. Raw packet parsing, transport,
asynchronous scheduling, system authorization and rendering need separate
tests. This harness does not establish operating system behavior.

The capture credit harness imports the production admission function. For
every pair of hardware and transport counts, including oversized counters,
it checks that admitting one more picture fits both the adaptive window
and the wire limit. Negative checks remove hardware accounting and permit
one extra picture. The harness checks the admission calculation. Separate
tests cover the serial producer, callback ordering and teardown.

The native permission harness checks that the two offers intersect exactly.
A viewer can send input only after approval and a picture receipt. Only an
approved host with the sound grant may send audio, and its timestamps must
be nonnegative and strictly increasing. Rejection preserves the last timestamp.
The three additional negative checks broaden the grant, remove the picture
receipt requirement and drop the sound permission check. Delivery of real
input and audio through operating system APIs requires separate testing.
