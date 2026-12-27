# Server transcode ownership

Use the [playback proof environment](../playback/README.md) and a fresh
receipt path outside the checkout.

```sh
python3 gates/server-actions/verify.py --out "$RUN/server-actions.json"
cargo test --locked -p ferrofin-mediaencoding --lib transcoding::manager
cargo test --locked -p ferrofin-mediaencoding --test transcode_limits
cargo test --locked -p ferrofin-hls -p ferrofin-traits --lib
```

The Forge receipt binds the production registration type, stop decision,
manager, harness and proof driver. Kani checks identity using two distinct
allocations and cloned handles. It checks the full integer domains for reader
counts and signed elapsed and timeout milliseconds, plus every combination of
cleanup flags. All twenty covers must be reachable. The gate also injects
faults into scratch copies and requires each named assertion to fail.

Only a matching registration can stop. The first stop decides whether to delete
files and release a live stream. Retries keep that decision. The idle reaper
rechecks readers and timeout under the registry lock before claiming a job.
The deterministic regression tests pause a stop or sweep on another job and
change the registry before resuming it.

A handoff keeps a published child, restores a previous owner when appropriate
and defers to a stop that already claimed the registration. Both checks for a
delayed deletion require its original registration. A blocking cleanup owns
the lifecycle guard across caller cancellation. The cancellation regression
holds the cleaner in flight while dropping its caller, then retries the stop.

The proof covers the synchronous decisions. It assumes the manager supplies the
selected registration and current activity while holding its lock. It does
not verify Tokio scheduling, caller authentication, OS process exit, effects
inside a reporter, or the filesystem. The source checks detect some wiring
changes and the runtime tests exercise those boundaries separately.
