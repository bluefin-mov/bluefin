# Connect authorization checks

These supplementary checks run offline. They have no release effect. The four
Rust tests run as part of the existing mesh-connect unit suite when applied.

```sh
cargo test --offline --locked -p mesh-connect --features native-account,mesh-protocols,update-host --lib -- \
    every_typed_consumer_requires_its_own_live_operation \
    identity_and_policy_refusals_never_select_transport_recovery \
    consent_and_admission_use_closed_public_records \
    session_transcript_binds_every_byte_in_order
python3 -B tools/connect-invariants/verify.py kani verus tlc
python3 -B tools/connect-invariants/verify.py lean
```

Use the [existing proof environment](../../gates/playback/README.md) for
Kani, Verus and TLC. Set `TLA2TOOLS_JAR` to the pinned jar. The last command
additionally needs cached hax 0.5.1 with Charon and Aeneas, the compatible
Rust toolchain and Lean 4.36.0. These extra tools are outside the proof pins.
The driver prints input hashes, accepts a separate source directory through
`--root` and uses temporary files. Run the two commands separately if the
proof tools and the extraction tool use different Rust installations.

## What is checked

* **Kani** uses the grant, trust and storage modules and copies the private
  reviewer predicate verbatim. The enrollment harness fixes a live revision
  and a common account, varies both installation endpoints, both member IDs
  and times, and checks the two distinctness rules together. The storage
  harness fixes a valid pair and resource, then varies operation, requested,
  stored and live generations, status and time. Both use unwind 35. The
  rotation harness spans two updates with arbitrary i64 times and u64 heads.
  All nine covers must be reachable.
* **Verus** checks the actual interval and lease bodies with the Rust lifetime
  constant. Induction over any finite chain preserves the initial admission
  window and sequence order. The initial interval must be valid. The issuer,
  identities, membership history and trustworthy time are separate obligations.
* **Lean** checks the unchanged comparison definitions from hax for exact
  read-only bindings, narrowing and transitivity, and the conjunction of two
  verification results. The small environment maps the infallible subset
  to Id, Int64, UInt64 and Fin (2^128). Derived Debug formatters are opaque.
  Full extraction correctness, arithmetic effects and all of Aeneas are
  outside these theorems.
* **Admission** models one browser, one player, two heads, two inner channel
  labels and a hop. Independent device and installation statements include
  foreign accounts, other heads and hop material. Withdrawal may interleave
  with proof checking and publication. The model checks admission and the
  selected application stream under ideal authentication and confidentiality.
  Resource approval is a precondition for sending. It excludes transport
  implementation, metadata and actual secret flows.
* **Suffix** models two writers, six heads including a common root, two
  libraries and independently pinned targets. It distinguishes an atomic
  signed log append from a later receiver publication. Complete prefixes,
  independent pinning, serialized durable transactions and exact comparisons
  are assumptions. A signed successor can propose a library swap. Only a
  subset may become active. No filesystem or partition liveness is implied.
  The two TLC models require six reachable scenarios and eighteen rejected
  model changes. These counts are separate from the release inventory.

## Native and browser interface

Use metadata from the same source with the unit suite's native features
and the browser site's WASM features. Use each build's rustc and supply its
target and host dependency directories. Run **both** commands. Native
success controls distinguish excluded browser APIs from misspelled imports.

```sh
python3 -B tools/connect-invariants/boundary.py native "$NATIVE_METADATA" "$NATIVE_DEPS"
python3 -B tools/connect-invariants/boundary.py wasm32-unknown-unknown "$WEB_METADATA" "$WEB_DEPS" "$HOST_DEPS"
```

Both targets must accept public membership types and reject a MediaRead
permit as owner, administrator or Remote evidence. The browser must lack
native enrollment preparation, consent approval, ledger, root, recovery and
vault imports. This checks Rust compilation. Review bridge payloads, browser
storage, manual copies and installed recovery separately.
