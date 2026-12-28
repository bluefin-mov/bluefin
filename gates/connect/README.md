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
