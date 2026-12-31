# Guarded Remote builds

Use [remote-build.py](remote-build.py) for a trusted foreground build on
macOS or Linux. It needs Python 3.9 or later. On Linux, enable this workflow
only on a host with pressure metrics, CPU affinity and `/usr/bin/ionice`.

## Choose storage

On the intended mounted build volume, create a dedicated private directory
once with mode 0700. Set `BUILD_STORE` to its physical absolute path. Keep
it outside all checkouts. Use a short path for Apple temporary files.
Use the **same directory** for all cooperating jobs on a host. The wrapper
locks it exclusively without waiting, rejects symlink components, shared
writable non-sticky ancestors and existing run names, and never creates a
missing root. Confirm the intended volume is mounted before provisioning.
A directory alone does not reserve a volume or guarantee a filesystem quota.

From the repository root, check current admission without creating files.

```sh
python3 -B tools/remote-build.py --root "$BUILD_STORE" check
```

The defaults allow 32 GiB of additional disk use and preserve 16 GiB free.
These are starting estimates. Choose the allowance for the complete command
including retained artifacts. Use `--budget-gib` and `--reserve-gib` before
`check` or `run`. A run repeats admission under the same lock it keeps until
cleanup. A busy or unmeasurable host, insufficient available space or fewer
than 100,000 available inodes stops admission. Retry later or select another
provisioned volume. There is no automatic eviction.

## Run one build

For [signed Remote qualification](../apps/bluefin-apple/native-remote/README.md#signed-device-qualification),
prepare the host tools, generated project and approved signing environment
as described there. Place the trusted helpers on PATH. Run all dependent
steps together so both packages see the matching retained libraries.

```sh
cd apps/bluefin-apple
export BLUEFIN_APP_PROFILE=provisioned BLUEFIN_NATIVE_REMOTE=1
export BLUEFIN_PASSKEY_RP_ID=bluefin.mov
python3 -B ../../tools/remote-build.py --root "$BUILD_STORE" --budget-gib 64 run pair-01 -- \
  sh -eu -c '
    BuildCore aarch64-apple-ios
    BuildCore aarch64-apple-ios-macabi
    BuildApps remote-ios
    BuildExpandedApple remote-mac-arm64
  '
```

On success, use `$BUILD_STORE/pair-01/apps/remote-ios/Bluefin.app` and
`$BUILD_STORE/pair-01/apps/remote-mac-arm64/BluefinMac.app` with the
[signature verifier](verify-remote-apple.py). Use a new name for every
attempt. A failed run may retain partial output. Only use verified artifacts
from a successful run.

For a Linux job, for example, run this from the repository root.

```sh
python3 -B tools/remote-build.py --root "$BUILD_STORE" run native-01 -- \
  cargo test --locked --lib --manifest-path apps/bluefin-apple/native-remote/Cargo.toml
```

## Limits and lifetime

- The one-minute load average must be below the logical CPU count. Linux
  also requires at least 4 GiB available memory and 10-second Linux pressure
  stall information (`some`) below 50% CPU, 15% I/O and 5% memory. These are
  admission checks. The wrapper lowers its own priority by 10 nice levels,
  sets one job for Cargo, Xcode, Make, CMake, Rayon and Rust tests, and
  disables Cargo incremental builds. Linux also limits the build to one
  allowed CPU and requests idle I/O priority for the command.
- The guard checks available bytes and inodes again before launch, every
  two seconds and at exit. It stops its own foreground process group if
  available bytes drop below the initial free space minus the allowance,
  measurements fail or it receives INT, TERM or HUP. Concurrent writers
  count against the same allowance and concurrent frees can mask growth.
  Bursts between checks can overshoot. Use a volume quota for a hard limit.
- `BLUEFIN_CORE_OUT` and `BLUEFIN_APP_OUT` point to the fresh run's
  `core` and `apps` directories. Only that invocation's `scratch` is
  disposable, including Cargo targets, DerivedData, temporary files, module
  and test caches. Cleanup uses pinned directory descriptors, refuses a
  replaced scratch directory or another mount and unlinks nested symlinks
  without following them. Existing runs are never swept. After a crash or
  cleanup refusal, inspect that run privately before reclaiming anything.
- Use a trusted command and toolchain. The wrapper keeps the current
  working directory, PATH, signing inputs, Cargo home and toolchain caches.
  It cannot confine unrelated caches, overridden build settings, detached
  services or commands that ignore these variables. Keep logs and release
  evidence outside scratch and source. The child inherits stdout and stderr.

Run the isolated tests from the repository root with
`python3 -B -m unittest discover -s tools/tests -p test_remote_build.py`.
