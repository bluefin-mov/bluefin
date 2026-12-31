# Local Remote validation

Use this optional pre-commit gate on a **trusted Linux checkout**. It runs
staged project code with your account permissions. Review the checkout,
index, hooks and local toolchain first. Do not enable it on untrusted
branches, with release credentials or on a worker with production access.

Prepare the [proof environment](../playback/README.md), the repository Rust
toolchain with rustfmt, Python 3.11+, Git and Node.js. Set
`BLUEFIN_FORGE_CHECKOUT` to a separate trusted checkout of the latest
Omnidia Forge main and `BLUEFIN_REMOTE_REPORTS` to an existing private
directory outside Bluefin. The [Connect check](../connect/release.py)
reads the published main ref using Git and compares the Linux binary to
both its upstream checksum and the reviewed Bluefin pin. Network failure
or a new unreviewed binary blocks the run. Refresh the trusted checkout
separately. The runner never updates pins or posts results.

Run once from the repository root after staging the intended changes.

```sh
python3 -I -B gates/remote-automation/run.py --reports "$BLUEFIN_REMOTE_REPORTS"
```

Add `--fix-format` to try one correction. To run with correction on every
local commit, first check for an existing hooks path or pre-commit hook.
If you already have hooks, call `gates/remote-automation/pre-commit` from
your existing pre-commit hook and propagate its exit status. Otherwise,
with the two environment variables exported, opt in for this checkout.

```sh
git config --local core.hooksPath gates/remote-automation
git hook run pre-commit
```

Remove that setting with `git config --local --unset core.hooksPath`
when finished. The hook runs the full sequence on every commit, which
can take several minutes. This local check can be bypassed and grants
no release approval.

## Scope and failure handling

The runner copies the **Git index** to a fresh private directory. Staged
files must be regular files with unchanged Git blob bytes. Unstaged edits
and untracked files are excluded. It checks that the index stays stable
and removes the disposable source copy on completion.

Each attempt runs Forge `ci check` and `ci run` with ephemeral state and a
fresh workflow. It checks formatting of the production Remote permission
module, browser grants, [capture and frame accounting](../../apps/bluefin-apple/native-remote/qa/benchmark),
Rust compiler availability, the [ownership probes](../PROOFS.md)
and the desktop app and host tests. Then the [Remote](../remote/README.md)
and [screen](../screen/README.md) drivers run their pinned Forge proof
contracts, cover checks and fault injections. The runner checks the ordered
step receipts and verifies the proof sets and source bindings against the
copy that ran. The other release suites, packages, real devices and signed
[release evidence](../connect/README.md) remain separate.

The printed private directory contains `result.json`, per-attempt workflows,
Forge checks, run reports, `steps.log` and available proof receipts. Keep
them private. Only `passed` with exit status zero qualifies the staged inputs.

* With correction enabled, an exit of 1 from the exact format step allows
  rustfmt to read only `apps/bluefin-universal/src/remote/permissions.rs`
  through stdin. A whitespace-only candidate is written into the disposable
  copy. Every gate restarts from the beginning, at most once.
* A successful corrected run returns `review-correction` and blocks the
  commit. Inspect `correction.patch`, apply the intended change locally,
  stage it and rerun. The original working tree and index are never edited.
* For `failed-<step>` or `blocked`, follow the handoff in `result.json` and
  inspect the last attempt or `error.log`. Any patch left by a failed
  attempt is diagnostic only. Repair semantic failures in the implementation
  and rerun. The runner never uses commands from logs or changes proof
  drivers, tests, thresholds or tool pins.

Exercise the orchestration fixtures without Forge, network or solvers.
Install rustfmt to include the actual formatter test.

```sh
python3 -I -B -m unittest discover -s gates/remote-automation -v
```
