# Bluefin Connect CI

Use a clean Linux checkout and the [proof environment](../playback/README.md).
Fetch the latest `main` of [Omnidia Forge](https://github.com/omnidia-dev/omnidia-forge)
into a separate trusted checkout. Compare the Linux executable digest with
the checksum in the same revision and the reviewed [Bluefin pin](../playback/tools.sha256).
The current pin comes from Forge `03d7cb7429db0eb88176a69ca4d133cd947ed598`.
Put that checkout's `bin/x86_64-unknown-linux-musl` first on PATH. Use the same
binary for GitHub authentication, CI, signing and verification.

Use a private persistent Forge state directory and a fresh absolute directory
for `BLUEFIN_RECEIPTS`, both outside the checkout. Initialize state once.
Retain the producer public key through a trusted channel before running CI.

```sh
forge connect github --check
forge --state "$STATE" provenance key
forge --state "$STATE" ci check gates/connect/forge.json
```

Review the workflow, target commit, clean source tree, toolchain and workflow
digest before running it. Keep a separate run ID per attempt. The workflow
covers the Connect model and verifier, schema upgrade, NAS handoffs, stream
revocation, native identity, update verifier, operator CLI and approval page.
The client-boundary scanner runs for all native clients. The
release verifier reassembles the signed stdout records per step. It checks
47 Connect, 19 Remote and 52 Screen counterexamples by step and source file.
It rejects a missing or extra group even if another group compensates for its
count. It also requires the exact
[ignored Rust test inventory](../../docs/bluefin/connect-test-exclusions.md).
Both the Linux and Apple statements must contain one complete
`authorization` result from [the in-memory benchmark](bench.rs). Each
producer measures 100,000 decisions and reports ordered p50, p95 and p99
in nanoseconds, with p99 below one millisecond. Lookup, storage and transport
are outside this measurement. Open device, relay and timing qualification
items still block deployment.

The grant proof varies the resource owner's identity and the authenticated
peer independently of the stored issuer and subject. It checks every byte
of both account and endpoint IDs and rejects zero IDs on accepted requests.
The caller still supplies the trusted owner lookup and authenticated session.

The enrollment model checks one request, five roles, two end-to-end
exporters and one relay hop. It assumes ideal signatures, distinct exporters
and separate offline recovery items. It checks the modeled player copy
even with either item disclosed. The receiver model also offers a later
history with a different player library. After activation each update must
retain a subset of the prior bindings, even if their count stays constant.

The short temporary directory lets Unix socket fixtures fit the kernel path
limit. The tests create private temporary subdirectories.

```sh
export BLUEFIN_RECEIPTS
forge --state "$STATE" ci run gates/connect/forge.json --id "$RUN_ID"
forge --state "$STATE" provenance export ci "$RUN_ID" "$BLUEFIN_RECEIPTS/run.prov"
forge --state "$STATE" provenance verify "$BLUEFIN_RECEIPTS/run.prov" --trusted-key "$PUBLIC_KEY"
forge github-status bluefin-mov/bluefin "$COMMIT" "$BLUEFIN_RECEIPTS/run.prov" "$PUBLIC_KEY" "$WORKFLOW_SHA256"
```

The last command previews a commit status. Publish only the matching reviewed
commit and successful digest. Keep raw receipts and logs private. The key
authenticates the producer's records. Physical devices, deployment, independent
witnessing and release artifacts need their own verification.

## Mandatory release check

The Linux workflow builds the static package and exercises Chromium and
WebKit before verifying the archived sources. In each engine the packaged
WASM creates public membership requests under a native ledger's current
head. The disposable reviewer models a previously paired installation by
saving the first installation ID. It checks the returning journal, refuses
another browser, reviews the restricted role and exercises replay and
revocation. The test does not use an operator's real account or perform
native user verification. Install the browser test
tools and web Rust toolchain described in the [site guide](../../apps/bluefin-gpui/site/README.md).
Set `BLUEFIN_WEB_RUSTUP` and `BLUEFIN_WEBKIT_BROWSERS` only if these need
separate rustup and Playwright directories. The workflow also runs the
screen and Remote proofs, migration tests, negative release checks and
the public-source scan. Keep the checkout clean throughout both runs.

The server step builds the current server, retains its SHA-256 and checks
the executable before and after seven separate process tests. Provide local
`ffmpeg` and `ffprobe` or set `BLUEFIN_TEST_FFMPEG` and `BLUEFIN_TEST_FFPROBE`.
Each fixture uses its own synthetic identities, short-lived database and
private host socket. The tests require an outstanding native decision and
match its action, comparison ID and request digest before one retry.
The approved-device test reuses a live channel after revocation, requires
closure on the next request and confirms the other device still works.
The private log records loopback timing samples in microseconds.
The isolated receiver fixture starts the binary again with a separate
signed history and an independently provisioned policy digest. It checks
closed HTTP account and resource routes, absence of a database grant,
readiness and closure of an idle authenticated channel on pin withdrawal. The server
tests include contending HTTP approval deliveries. A second relay pass
runs with three threads and the same recovery deadline. The direct loopback
tests do not qualify a deployed relay.

The platform step requires the GPUI Linux development libraries, the
`wasm32-unknown-unknown` and `aarch64-linux-android` Rust targets, Android
SDK and NDK, a JDK 17 Gradle installation and an offline Gradle cache.
Supply `ANDROID_HOME`, `ANDROID_NDK_HOME` and `BLUEFIN_ANDROID_JNI` for the
existing three-ABI Gradle prebuild check. If necessary set `BLUEFIN_GRADLE`
to the Gradle executable, `BLUEFIN_JAVA_HOME` to the Android JDK and
`BLUEFIN_DESKTOP_LIBS` to the development library directory. The JVM tests
and ARM64 Rust check do not exercise packaged native code on a phone.

On an independent Apple Silicon host with a working Secure Enclave, use
the same Forge revision's checksum-verified `bin/aarch64-apple-darwin/omnidia-forge`
as `forge`. Use Xcode with iOS and tvOS SDKs and Rust 2024 support. Repeat
the producer setup with its own state and identity. Run the same commands
using `gates/connect/apple.json` and export `apple.prov`. The test uses
disposable values and never requires a production credential. The SDK
checks type-check both applications with their bridging header and the
platform SDKs, without linking the native archives or optional AetherEngine.
Test signed apps on actual devices separately.

Provision the protected release worker outside the source checkout. Set
`BLUEFIN_FORGE_CHECKOUT` to a trusted checkout of the latest Forge main.
The executable must also match the reviewed Bluefin checksum. Store
`run.prov`, `apple.prov` and `latency.prov` under `$BLUEFIN_FORGE_RECEIPTS/$COMMIT/`
on a private read-only mount. Retain these protected values independently
of incoming evidence and review any change before accepting a new pin.

| Producer | Public signing key | Approved definition digest from CI check |
| --- | --- | --- |
| Linux | `BLUEFIN_FORGE_PUBLIC_KEY` | `BLUEFIN_FORGE_WORKFLOW_SHA256` |
| Apple | `BLUEFIN_APPLE_FORGE_PUBLIC_KEY` | `BLUEFIN_APPLE_FORGE_WORKFLOW_SHA256` |
| Linux game timing | `BLUEFIN_FORGE_PUBLIC_KEY` | `BLUEFIN_LATENCY_FORGE_WORKFLOW_SHA256` |

Run the wall-clock test separately on the same clean source revision.
Use the Linux producer commands above with `gates/connect/latency.json`,
a unique ID and `latency.prov`. Retain failed attempts too. Verify the
digest from `ci check` independently. The release gate reads the signed
stdout and requires the exact ignored test to run once with 64 acknowledged inputs in each of
five schedules. The fifth schedule sends pairs at the same 17 ms base interval
as the single-input test. Each schedule must report round trip, wake,
outbound, reply and return times once, with ordered percentiles and maximum.
The five measurements describe the same inputs, for 320 acknowledgements
in total. Source CI alone cannot satisfy this check.

Run `python3 -I -B gates/connect/release.py "$COMMIT"` from the clean
Bluefin checkout. Configure GitHub's protected `bluefin-release` environment
and `BLUEFIN_FORGE_RUNNER` or the equivalent protected GitLab worker tagged
`bluefin-forge`. On a mirror, provide `BLUEFIN_GITHUB_CHECKOUT` pointing
at the matching official GitHub checkout for Forge's repository check.
After verifying all three statements the CLI refuses publication while the
Consolidation and release acceptance section in the Connect checklist
contains incomplete items or the test inventory has open blockers. A
signed source result remains useful for review while deployment is on hold.
Checklist review still requires actual evidence for each entry.
Missing evidence must block publication. A successful status on GitHub
alone is insufficient. Never grant untrusted pull requests these mounts.

The default command and the rollout verifier include the
[Android hardware checklist](../../docs/bluefin/connect-android-hardware.md).
Web signing selects `web` and Apple package preparation selects `apple`.
They use the full shared security checklist and the same signed workflows,
including Android host tests. Neither package contains the Android app.
A package check cannot qualify a combined rollout or Android key custody.

Both releases and manual web signing or Apple package preparation require
the three signed runs. The local web preflight and inventory listing remain
available without release access. Evidence covers the tested source and
the named checks. Continue verifying final artifact signatures, publisher
checkpoints, deployment identity, device results and rollback readiness
separately. No release job should infer a device approval from a CI run.

## Web player updates from a deployed baseline

Run [player.py](player.py) from a clean, trusted release checkout. The incoming
source must be one clean commit directly on the independently established
`BLUEFIN_PRODUCTION_BASE`. Use the actual live commit, tree, installed version
and retained live site, including headers. Confirm these against the deployed
version before starting. Never select a baseline by branch name or infer it
from the proposed patch. Keep both source and sites immutable during review.

This path scopes the shared Connect and Identity checklist to general releases.
The usual web, Apple and full release commands still require the checklist.
The dedicated player path retains the three signed source workflows, test
blockers, package preflight, offline publisher and checkpoint checks. It
rejects any change outside the explicit player file list, including changes
to Connect, other clients, dependencies or release tools. Only the old room
presenter can be deleted. Verify the whole delta for authority changes even
inside allowed modules. The archive comparison covers the shipped sources,
portable launchers, Remote downloads and unrelated assets. Review the
generated player, source privacy, license obligations and rollback plan too.

Use the protected review file and digest settings described below. For this
path the JSON schema is `bluefin/web-player/v1`. Review the fields returned by
`player.scope(source, base, commit, live, site, installed)[0]` against the
independent deployment record, the exact candidate and test results. Add
`tests`, an object with exactly the twelve names in `player.TESTS`. Each value
contains the full Forge workflow `name` (`qa-player-<first ten commit digits>-<suite>-<run number>`),
its reviewed `workflow_sha256` and the successful `statement_sha256`. Pin the
review digest independently. Keep each signed `<name>.prov` beside the other
statements in the candidate receipt directory. Require both layout engines,
jumps, glass, Picture in Picture, Safari playback, stream capabilities and edge
tests, Remote, both policy engines, the three interactive 3D room suites
and the package scope check. The signed
scope output starts with the two manifest lines in the reviewed order. Each
line binds the build ID and SHA-256 of the indented path-to-digest JSON for
the uploaded bytes. The canonical publisher inventories cover headers too.

Use absolute paths. Supply `--package "$PACKAGE_SITE"` only when staging
preserved Games and Remote files on the verified static build. Keep the web
inventory outside both sites. The first invocation prepares the signing input.
After offline signing the second command verifies the exact inventory.

```sh
PLAYER=gates/connect/player.py
python3 -I -B "$PLAYER" "$COMMIT" "$SOURCE" "$LIVE" "$SITE" \
  --installed "$INSTALLED" --signing-input "$INVENTORY"
python3 -I -B "$PLAYER" "$COMMIT" "$SOURCE" "$LIVE" "$SITE" \
  --installed "$INSTALLED" --verifier "$TOOL" --publisher-pin "$PIN" \
  --signature "$SIGNATURE" --state "$STATE"
```

Follow [the web publisher procedure](../../docs/bluefin/post-quantum-trust.md#static-site).
Only after independent production readback repeat the verification with
`--record` using the previous installed version and retained baseline.
No command here uploads or activates a build. An unavailable signed source
workflow, missing proof or failed check stops release.

## Compare retained CI outputs

For a separate byte comparison, retain the Linux run's `site/`,
`candidate/server`, `connect.json`, `screen.json` and `remote.json` beside
the three statements on the protected read-only mount. Preserve the
directory layout. From the same clean revision, run
`python3 -I -B gates/connect/artifacts.py review "$COMMIT"`.
It first uses the existing protected source verification. It then compares
the canonical static inventory against both ends of the browser step,
each JSON report against its own proof step and the server against the
process test log. A run made before the digest rows were added cannot
establish this match. Keep earlier statements unchanged.

This comparison identifies the CI bytes only. It does not qualify a product,
verify a publisher signature, clear a checklist entry or record a deployment.

## Independent qualification of a candidate artifact

Use `python3 -I -B gates/connect/qualify.py "$COMMIT" "$ARTIFACT"` on a
protected worker. This command has no signing, publication or activation
authority. This classifier does not authorize web signing. Only the dedicated player procedure above selects player qualification.
It classifies the complete delta from the protected deployed revision
`BLUEFIN_PRODUCTION_BASE`. It checks the same three source receipts.

* `application` accepts only reviewed presentation files. Require regression,
  security-baseline, package-isolation and rollback evidence.
* `browser-approval` is the first scoped Connect feature. Also require
  authenticated-consent, withdrawal, migration and physical-acceptance.
* `rollout` requires the entire release checklist and full-acceptance as
  well. Changes to the kernel, storage, dependencies or an unclassified
  combination need this level. A product label cannot lower it.

Set `BLUEFIN_SCOPE_REVIEW` to the absolute path of the independently
reviewed private JSON manifest outside the checkout. Pin its digest as
`BLUEFIN_SCOPE_REVIEW_SHA256` in protected configuration. Include `schema`
(`bluefin-qualification/v1`), `base`, `commit`, `category`, `artifact_sha256`,
the sorted repository-relative `files`, `statements` (Linux, Apple and
game statement hashes in order) and `evidence` mapping the exact names above
to hashes of sibling files named `<name>.evidence`. Review the evidence
and package isolation before pinning. Matching hashes establish which
material was reviewed. They cannot evaluate the reviewer's conclusions.

## Live relay qualification

Run `python3 -B gates/connect/relay-check.py --use-configured-relays` as a
separate Forge step from the clean revision with the reviewed application
relay policy. This opt-in check contacts the configured relays. They can see
network addresses, ephemeral endpoint identifiers, timing and traffic volume.
It generates its own disposable identities and listener. It exercises manual
code resolution, delayed registration and a relay-only pinned PQ handshake
with an Iroh network-change notification. It sends no protected resources.
Retain the signed receipt separately. The fixture cannot certify a deployed
NAS, relay operator logging, a physical network switch or direct fallback.
