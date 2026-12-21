# Bluefin changes to noq-proto 1.7.0

Updated on 2026-12-21 from https://static.crates.io/crates/noq-proto/noq-proto-1.7.0.crate
Archive SHA-256 554fa94a7dd9ef63d7b2dbf7d851466945d4ee6a0f76f512dba1f3a406d2a872
Upstream commit 192aa482b8f4cdbf39f97b757cebb6b4a787f023 at noq-proto
License MIT OR Apache-2.0

Carry forward bounded contiguous chunk coalescing, independent compaction buffers and their regression tests in the receive assembler.

The patch set was ported from Bluefin's modified noq-proto 1.4.0. Files differing from the published crate include this notice.

- BLUEFIN-PATCHES.md
- src/connection/assembler.rs

Agent OpenAI Codex, GPT-6.3 Astra, Codex harness in T3 Code.

## Earlier implementation notes

Bluefin's local change adds `coalesce_contiguous` after adaptive compaction still exceeds MAX_CHUNKS. It first counts actual disjoint runs and rejects more than MAX_CHUNKS before allocating or copying. Otherwise it merges each adjacent run, retaining single chunks without copying. It operates only on the sorted, deduplicated output of defragment. Temporary payload allocation and bytes copied per call are at most the buffered unique payload, which the transport receive window already bounds. The original MAX_CHUNKS and COMPACT_THRESHOLD protections remain, with no receive/send-window reduction.

Local regressions cover mixed large/small contiguous data behind a missing byte, exact ordered and unordered bytes/offsets, overlapping retransmissions, copy bounds, no repeated copy of a single retained run, and rejection of real gap floods before copying. Existing assembler and protocol regressions remain.

A subsequent independent allocation regression reproduced retained-memory amplification in the upstream PR867 compaction path, independently of the local fallback. Slices of one compaction allocation survived across generations through unrelated output runs while the accounting reported only their lengths. Bluefin now transfers an independently owned buffer for each copied output run rather than splitting one shared backing allocation. Adaptive size thresholds, ordering, overlap trimming, chunk/run limits and receive/send windows are unchanged. Buffer capacity and allocator overhead remain estimates, not a hard memory quota.

The standalone `qa/compaction-retention` check includes this production assembler verbatim and measures live requested allocations with realistic frame overhead, an 8 MiB offset span, growing separated runs and agreeing duplicates. It checks exact output and allocation release after drop. BuildCore runs it before producing Apple libraries. It is test-only and is not a client dependency or artifact. The earlier four-window regression guard fails before the repair and is not a newly asserted protocol bound.

Local implementation and tests were authored by gpt-6.1-sol through T3 Code -> Codex harness. No third-party issue proposal code was copied. The local change still requires independent integration review; this implementation task does not claim to independently review itself.

The two client Cargo roots select this modified crate with explicit path patches. No registry source was edited. Remove the backport only after a compatible maintained release contains and qualifies all these fixes. No advisory is suppressed or remapped by this patch.
