# Bluefin changes to netdev 0.48.1

Updated on 2026-12-21 from https://static.crates.io/crates/netdev/netdev-0.48.1.crate
Archive SHA-256 f5d2d03a8549713c9017d647eeb25c7e472c3fdb5ee35da3c2060c1b604b8ae8
Upstream commit df195cc2e55c93645c1f84c7ce6ad41edf92abcc at repository root
License MIT

Keep iOS, tvOS and visionOS interface enumeration on public system APIs and preserve the Darwin IPv6 flag fallback.

The patch set was ported from Bluefin's modified netdev 0.47.0. Files differing from the published crate include this notice.

- BLUEFIN-PATCHES.md
- Cargo.toml
- README.md
- src/interface/ipv6_addr_flags.rs
- src/interface/mod.rs
- src/os/darwin/ipv6_addr_flags.rs
- src/os/mod.rs
- src/os/unix/interface.rs
- src/os/unix/link_speed.rs

Agent OpenAI Codex, GPT-6.3 Astra, Codex harness in T3 Code.
