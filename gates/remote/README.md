# Remote permission proofs

Run from the repository root with the pinned playback proof environment and a
new output file outside the checkout.

```sh
python3 -B gates/remote/verify.py --out "$RUN/remote-proofs.json"
```

The driver binds production Remote, renderer, gateway and permission sources,
the harnesses, the verifier drivers and the tool manifest into a receipt. It
checks Kani cover counts and injected faults and extracts the production clock
calculation for a Verus postcondition check. Optional `--source-archive` requires
matching covered files in the distributable archive.

The transition harness is appended as a private child module to the unmodified
production permission source in a temporary proof directory. Its access to
private fields exists only in that proof build. Application callers still
cannot construct or clone a queued action or write permit.

The state induction proves the constructor establishes the invariant and every
video, presentation or revocation operation preserves it. Open states have a
nonzero owner. Closed states own no video or display. A displayed frame has a
representable source deadline, precedes that deadline and cannot extend it
beyond the most recent validated video. Arbitrary rejected operations preserve
their previous data. These base and step results compose over every finite
sequence of those operations on one permission instance.

A separate admission harness checks queueing from any state satisfying the
invariant, including an older display with newer source video. The retained
action harness represents any previously admitted action with a witness for
its original picture and issue time. It performs arbitrary permission state
changes before creating a write and again before flushing it. Both checks must
use the original owner and the minimum of the original picture deadline and
100 ms input deadline. Revocation, clock regression and deadline equality deny
permission. Recovering video cannot renew the original queued action.

The witness assumes the action was produced by the queue method. The admission
proof establishes that assumption. The type system separately prevents callers
from forging or duplicating these private values. Unique session IDs, serialized
access and the relationship between received video, presented surfaces, time
sampling and the actual socket remain caller assumptions. The driver checks
selected production call sites and runtime tests exercise them. These checks do
not prove async scheduling, caller authentication, FFI, network effects, drivers,
GPU behavior or the entire application.
