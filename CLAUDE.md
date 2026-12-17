@AGENTS.md

# Ferrofin server reference

The root Rust workspace is pinned to **1.100.1**. Client workspaces have their own manifests and build instructions.

## Compatibility

- The [vendored contract](contracts/README.md) defines routes and PascalCase responses. Keep every operation registered. An unknown implementation must return 501 instead of a misleading 404 or a fabricated success.
- For parity changes, compare behavior with the C# release pinned by `UPSTREAM_TAG` and `UPSTREAM_COMMIT` in `crates/ferrofin-api/src/handlers.rs`. Record verified operations and divergences there. Run `cargo test -p ferrofin-api --test contract_superset` and exercise the affected path. An HTTP probe alone cannot establish parity.
- Keep manager interfaces in `ferrofin-traits`, implementations in the service crates and composition in the server. Preserve the flat item model and the existing HTTP error mapping.
- Use runtime SQLx queries and append-only SQLite migrations. Preserve existing database compatibility. Exercise database changes against fresh and adopted libraries. Validate query plans on representative data.
- Keep plugin isolation, authorization, path containment, source restrictions and opt-in media writes intact. See [feature coverage](docs/FEATURES.md) and [extensions](docs/EXTENSIONS.md).

## Checks

Server dependencies use `[workspace.dependencies]` and `dep.workspace = true`. Follow [the contribution guide](CONTRIBUTING.md) for dependency audits, lint, tests, coverage and release notes. The [CI workflow](.github/workflows/ci.yml) defines the automated gates.

- [Adoption](gates/adoption/README.md) and [round trips](gates/roundtrip/README.md) cover existing libraries and migration safety.
- [Benchmarks](gates/bench/README.md) describe release measurements. Preserve the workload and reference version when comparing performance.
- Follow the project conventions for [logging](docs/conventions/LOGGING.md), [metrics](docs/conventions/METRICS.md) and [tracing](docs/conventions/TRACING.md) when those surfaces change.
