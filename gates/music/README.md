# Music release checks

Run from the repository root in the [pinned playback proof environment](../playback/README.md).
Use an existing private output directory outside the checkout and a new receipt name on each run.

```sh
python3 -B gates/music/test_verify.py
python3 gates/music/verify.py --out "$RUN/music-proofs.json"
python3 gates/music/verify.py --out "$RUN/music-site.json" \
  --source-archive "$SITE/assets/$BUILD_ID/source.tar.gz"
```

The first command runs fast checks on the gate itself. The second runs the
proofs. Use the third for a packaged website. It requires exactly one matching
copy of each covered production file in the corresponding source archive and
records the archive hash. Retain the commit, binary and package digests with
the receipt. An archive comparison establishes only source correspondence.

The release comparison in `gates/run bench --previous IMAGE` runs both playback
and music proofs before starting the benchmark. Changes to the checkout or
missing proof tools, source fragments, covers, expected counterexamples or
valid Forge receipts stop the release comparison. Review the session's
`proofs.log` for both gates. Proof tools have no runtime role in the client.

## What the gate verifies

The driver snapshots the named production files, harnesses, tool pins and
proof drivers. It runs Forge with a workflow named `bluefin-music` and
`--require-proof`. Each contract includes the digest of the source map and
the exact generated verifier inputs. A changed input invalidates the run.
Caller checks are structural and guard against accidental disconnection.

Kani checks nine Rust harnesses with 36 required covers.

* Recording comparison uses the production `compare` function and entire
  `decision` module. Equality tokens stand for normalized names, artist sets,
  editions and valid recording codes. Optional explicit flags and durations
  cover their full Rust domains. Conflicts prevent selection even with a
  matching code. The duration tolerance is inclusive at 2,000 milliseconds.
* The two candidate updates come from `library_match`. Each update preserves
  the missing, unique or ambiguous classification independently at each
  evidence level. An ambiguous stronger match cannot fall back to metadata.
* The unified library's `Components` implementation is checked for a join
  in any four-node forest whose parent indices never increase. A probe
  verifies the resulting representative and path compression. A separate
  check uses the production conflict condition, arbitrary distinct-value
  counts and up to three durations, including a chain whose endpoints
  disagree despite two individually acceptable gaps.
* GPUI's `music_policy` module ranks playable copies in Apple Music, NAS,
  device, then other order. Unavailable candidates cannot displace a row
  and equal priorities keep the first copy. An explicit local choice
  shows or hides a favorite. Otherwise a song needs a confirmed provider
  star. Non-song rows stay hidden. For a granted song, each toggle flips
  visibility and two toggles restore it under an unchanged provider flag.
  For library and device rows, the two extracted scope checks require
  the matching active account.

Verus proves two per-row updates. The occurrence check uses the production
`additions` step with a bounded previous count in place of a map lookup.
Only occurrences above the retained count append indices, in increasing
source order, for playlists up to 10,000 rows. The import preview check
uses the GPUI match arms with opaque 128-bit IDs. A match appends exactly
one ID, preserving repetitions. Missing and ambiguous rows increment only
their own counter. The bound of 5,000 includes skipped rows.

Ten injected defects must each fail in scratch space for the expected
reason. They relax edition checks, break scope isolation, admit weak
matches as recordings, allow a downgrade from ambiguity, invert source
priority, bypass a local favorite override, discard a negative override,
repeat a historical occurrence or miscount an ambiguous preview row.
The gate injects all faults in temporary copies. Review changes to
extraction sites, bounds, pins and counts alongside the production change.

## Limits

These checks assume correct normalization, validated IDs, accurate provider
metadata and playability, ordered search responses, correct collection
lookups and current session inputs. They do not establish those assumptions,
the construction of all recording keys, complete graph projection, favorite
persistence, authorization, UI behavior, network behavior, decoder or compiler
correctness. Keep parser, integration, account-switching, playback and device
tests. Run the gate again after changes to any covered input.
