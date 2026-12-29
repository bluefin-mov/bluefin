# Game action lifetime proofs

Run from the checkout root with the pinned [playback proof environment](../playback/README.md).
Keep the output outside the checkout and choose a fresh receipt name.

```sh
python3 -B gates/games/verify.py --out "$RUN/game-proofs.json"
python3 -B gates/games/verify.py --out "$RUN/game-package-proofs.json" \
  --source-archive "$SITE/assets/$BUILD_ID/source.tar.gz"
```

The gate imports the entire production `games/resources.rs` module. Kani checks
all `u64` serial values and arbitrary authorization flags. The eleven harnesses
have thirty required cover points. Forge checks the proof-bearing workflow,
checker digest, source map, generated verifier input and successful receipt.
The driver rechecks source and tool hashes before writing the receipt. Optional
archive verification requires matching copies of the six covered production
files. The archive and release artifact hashes belong with the receipt.

The induction harness checks the default state and one arbitrary transition
from every valid gate state. A pending ticket belongs to an active gate and
equals its latest nonzero serial. The harness compares every field against
the expected result of activation, revocation, admission or completion.
Denied operations must preserve the owner, including at counter exhaustion.
This invariant composes across any finite sequence on the same gate. It
assumes serialized access through those methods. It does not establish
caller identity across different gates or the lifetime of external handles.

The proved contract requires an active game library and authorization to admit
an action. Completion checks current authorization and the current pending
ticket. Successful completion consumes the ticket. A newer admitted action
supersedes an older one. Revocation and activation clear pending work. Tickets
never wrap at `u64::MAX`, and reactivation cannot revive an old operation.
Idle status is true only for an active gate with no pending action.

Three additional arithmetic harnesses extract the native source reader's actual
chunk guard, per-item budget selection, manifest count predicate and total bound.
For arbitrary `usize` lengths, the chunk step maintains `used <= limit` without
overflow. A successfully bounded item preserves the 64 MiB aggregate budget and
its per-format bound. One deduplication step preserves the 128-record manifest
count. These are inductive step checks. They assume the vector length reflects
the retained bytes, the loop calls the checked operations, and each visited row
appends at most once. They do not prove the allocator, HTTP client, JSON parser,
JavaScript implementation or loop refinement.

The driver also mutates eleven decisions in temporary files. Every mutation must
produce its intended counterexample. A compiler failure, missing assertion
failure or successful mutated proof fails the gate.

Production imports obtain a ticket before asynchronous work and consume it
before applying results. Lifecycle callers activate and revoke the gate.
Structural checks require those calls in the covered production sources.
Review their placement when changing the callers. Structural checks do not
prove all possible paths reach those calls or pass the correct authorization.

The gate prevents stale library mutations. It does not cancel filesystem or
network work. The task and underlying APIs still own their handles and cleanup.
It does not prove game emulation accuracy, source ownership, UI rendering,
controller behavior, external applications, platform drivers or compiler
correctness. Existing playback and Music proofs cover their own stated
contracts. No repository-wide formal verification claim follows from these
receipts.

## Connect controller checks

The release batch requires a separate controller receipt alongside the game
library action receipt. To check just the controller, use the
same pinned tools and a fresh output directory. Omit the archive argument for
a checkout-only run.

```sh
python3 -B gates/game-controllers/verify.py --out "$RUN/pad.json" \
  --source-archive "$SITE/assets/$BUILD_ID/source.tar.gz"
rustc --edition 2024 -O gates/games/controller_bench.rs -o "$RUN/controller-bench"
"$RUN/controller-bench"
python3 -B gates/games/frames/run.py "$RUN/frames"
```

Forge checks six Kani harnesses and eleven required cover points against the
production decoder. Two seats cannot own the same offered port. An invalid
first snapshot produces no input. Opposing directions cancel. Replaying a
snapshot cannot renew the initial 500 ms hold. A pause clears pending input.
Every accepted cartridge chunk fits the transport and remaining declared
length. Placement must exclude ineligible offers. Save acknowledgements must respect the active writer and revision. The driver also requires counterexamples from five faulty variants.
These checks assume the host already admitted the channel, assigned the seat
and supplied a monotonic clock. They do not establish network identity, clock
accuracy, scheduling deadlines or correctness of the external emulator.

The controller microbenchmark excludes I/O. The frame check needs the
player's locked dependencies in the offline Cargo cache. It runs original
Master System, Game Gear, SG-1000 and PC Engine cartridges with scripted
inputs, verifies visible responses and sound sample production, and reports
900 timings per system after a 20-frame warmup. The timer includes the core
and RGBA generation. It excludes the test player's pixel analysis, save I/O,
GPU upload, audio playback, transport and display. A frame over budget in
this test is not a measured display drop. Compare the same hardware, workload,
power settings and background load.

From the GPUI directory, use the staged public bundle and the Playwright
environment described in the site guide. The two ignored tests below open
temporary game rooms using the configured relays. The browser receives a
disposable invitation through a pipe and sends a synthetic cartridge.

```sh
node tests/phone-controller.mjs
BLUEFIN_CONTROLLER_ENGINE=webkit node tests/phone-controller.mjs
node tests/game-room.mjs "$SITE"
node tests/games-library.mjs "$SITE"
BLUEFIN_TEST_SITE="$SITE" cargo test --locked --features render-tests --lib \
  games::room::tests::live_ -- --ignored --test-threads=1
```

## Repository resource inventory

```sh
python3 -B gates/games/resource_inventory.py --out "$RUN/resource-sites.json"
```

The inventory lists first-party application and crate source paths, hashes and
line locations for explicit cleanup, tasks, synchronization, I/O, unsafe or
foreign runtime boundaries, and action or authorization sites. Existing named
proof obligations are identified separately. Every whole-file verification
flag remains false. Comments and test blocks inside production files can also
match these lexical expressions. This is a work inventory for review and
subsequent proofs, with no inference that a matched site has a defect or that
an unmatched site is safe. Vendor, generated build output, fixtures and test
folders are excluded. An absence from this report cannot establish coverage.

### Scan a rendered invitation

The opt-in test opens two disposable Chromium profiles, loads both pages
from the staged build, scans the host canvas at native resolution, picks
a game and checks the transition to a phone controller. It needs the configured
Connect relays and a local Chromium installation for Playwright. Keep traces
and recording off to avoid retaining the temporary invitation.

```sh
npm install --prefix "$RUN/qr" --ignore-scripts --no-audit --no-fund pngjs@7.0.0 @zxing/library@0.21.3
export NODE_PATH="$RUN/qr/node_modules:$NODE_PATH"
node gates/games/phone_session.mjs "$SITE" 1
node gates/games/phone_session.mjs "$SITE" 2
node gates/games/phone_session.mjs "$SITE" 1 --keypad
BLUEFIN_TEST_WIDE_DISPLAY=1 node gates/games/phone_session.mjs "$SITE" 2 --keypad
```

The keypad cases scan two different invitations. A synthetic CHIP-8 program on the execution phone waits for input from an independent controller. The check requires a pixel to change on the returned image. These browser profiles share one machine.
