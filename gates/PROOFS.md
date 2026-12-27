# Release proof workflow

Use the [pinned environment](playback/README.md) and a clean, stable checkout.
Use a fresh private output directory outside the checkout for each run.

```sh
python3 -B gates/prove.py --out "$RUN/checkout"
python3 -B gates/prove.py --out "$RUN/web" --source-archive "$SITE/assets/$BUILD_ID/source.tar.gz"
```

The checkout command verifies playback, music, Remote, screen signaling, games
and server transcode decisions. The web command reruns the five client suites
and matches their covered sources to the given package. No server code is
expected in that package. A changed source, reused receipt path, missing
proof, failed counterexample check or mismatched archive stops the run.
Keep each directory, including the individual receipts and final
`proofs.json`, together with the release commit and artifact digests.

A failed run can leave diagnostic receipts. Only a successful process with
a complete summary qualifies the named checks. Receipts are hashes of local
evidence. They do not authenticate an arbitrary third party's build.
Run the separate site checker, runtime checks and post-deploy verification
against the same version. A proof for a source decision cannot qualify a
browser, native library, device, service, entitlement or physical display.

The release benchmark checks source stability before and after the checkout
command. The two orchestration fixture suites run without solvers.

```sh
python3 -B -m unittest discover -s gates/tests -p test_prove.py
bats gates/tests/run.bats
```
