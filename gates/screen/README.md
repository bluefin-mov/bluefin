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
