# Playback release checks

Run these checks in the pinned Linux build environment, with a fresh receipt
path outside the checkout. The client and server have no runtime proof dependencies.

```sh
python3 gates/playback/verify.py --out "$RUN/playback-proofs.json"
python3 gates/playback/verify.py --out "$RUN/site-proofs.json" \
  --source-archive "$SITE/assets/$BUILD_ID/source.tar.gz"
```

Use the second command for the web package. It also requires exactly one copy
of each covered source file in the archive, with matching bytes. Keep the
receipt, commit ID, binary and package digests together. Verify artifact hashes
again before deployment. A matching archive does not prove compiler correctness.

The release comparison in `gates/run bench --previous IMAGE` checks a clean
commit and runs the proof gate before benchmarking. A dirty or changed checkout,
missing tools, changed digests, incomplete proofs, missing covers or a surviving
injected defect fail the gate. Running ordinary unit tests or a development
benchmark alone does not qualify a release.

## Environment

Use the exact executable hashes in `tools.sha256` on the release host. Put Forge,
the Kani 0.69.0 tools including CBMC, Verus, Z3 and Java 21 on PATH. Use the
matching Rust toolchain for Verus and set `TLA2TOOLS_JAR` to the pinned jar.
The host must provide the corresponding toolchain libraries and solver support.
Review changes to the pins, expected proof counts, harnesses, coverage or model
bounds together. Never regenerate expected values merely to make a run pass.

Forge runs each verifier with a pinned workflow definition and `--require-proof`.
The driver checks the step, command, workflow, contract and receipt digests.
The source hash list binds all three contracts. The driver also runs negative
checks in scratch space and requires each to fail for its intended reason.

## Coverage and limits

* Kani checks the production authorization decision, relay bitrate ceiling,
  timestamp conversion, rejection of stale completions, concurrent reservation
  arithmetic, disk capacity and alias accounting. The harness imports production
  modules or extracts the relevant functions. This checks the predicates for
  their modeled inputs. It does not establish every caller holds a valid grant.
* Verus checks the inclusive byte range conversion under the production bounds
  predicate. Removing the final byte must invalidate the postcondition.
* TLC enumerates 144 states of a lifecycle with three generations and two frame
  slots. Stale display, loss of the room at retirement and capacity overdraft
  must each violate the invariant when introduced separately. This is a bounded
  model, not a refinement proof for native decoders or GPU drivers.

Keep behavioral tests for cancellation, packet loss, passkey separation, actual
decoder output, display ownership and controls. Hardware, OS frameworks, codecs,
remote services and the rest of the application lie outside these proofs.
