# Bluefin

## Task brief

Use the request to fill in what matters for this task. A short request is enough to start.

- **Objective** — What should a person be able to do, on which client or server?
- **Deliverables** — Identify the changed behavior, regression coverage and any requested release or documentation.
- **Acceptance** — Specify a reproducible check for the outcome and the important behavior to preserve. For performance work, compare the same workload and environment before and after.

Carry the task through implementation and verification. Diagnose failures, correct the cause, and rerun the affected checks. Continue independent work when a dependency is unavailable. Ask only when a missing decision or authorization changes what can be delivered. Report results and remaining gaps with the tested build and environment.

## Verification by scope

| Change | Evidence |
| --- | --- |
| Shared browsing, input or motion | From `apps/bluefin-gpui` run `cargo test --locked --features render-tests --lib`. Exercise the changed interaction, cancellation and reduced motion on the affected client. |
| Public website | Follow [the static build and browser checks](apps/bluefin-gpui/site/README.md). Use a fresh profile. Check the delivered bytes, request destinations and recovery after reload. |
| Apple host | Use [the host tests](apps/bluefin-apple/README.md) with the matching packaged player. Distinguish simulator from physical device results. |
| Server | See [server constraints](CLAUDE.md) and [contributing](CONTRIBUTING.md). Exercise changed stateful paths over HTTP. Use the applicable contract, migration, adoption or playback checks. |

## Public boundary

Keep personal identifiers, machine paths, private endpoints, library contents, credentials and pairing material out of public files, examples, commits and screenshots. Use disposable data. Run the [source privacy check](gates/public-source/README.md) with local markers kept outside the checkout. Inspect packaged files, including decoded WebAssembly and the source download, before publication. Deploy only when authorized and verify the published version.
