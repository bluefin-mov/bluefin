# Bluefin desktop

Run `bluefin` (on Windows, `bluefin.exe`) from the package directory.
On first launch, Bluefin opens a local library without asking for a server
address or a password. Open Settings to add media or use Bluefin Connect to
link another device. Manual sign-in and setup remain available for legacy
libraries.
The launcher forwards UI arguments such as `--television`.

The launcher links the full Ferrofin server library. It holds a user-profile
lock and one OS-assigned IPv4 loopback socket across API restarts. The window
opens after migrations and API startup. Closing it drains Ferrofin and releases
the socket. Server shutdown or failure also stops the window. Launching the UI
directly skips local hosting.

## User data

| Platform | Persistent root |
| --- | --- |
| Linux | `$XDG_DATA_HOME/Bluefin/Ferrofin` or `~/.local/share/Bluefin/Ferrofin` |
| macOS | `~/Library/Application Support/Bluefin/Ferrofin` |
| Windows | `%LOCALAPPDATA%\Bluefin\Ferrofin` |

The directory contains the database, configuration, cache and logs. Unix
requires a user-owned private directory (0700). A second launcher refuses to
open the same profile. Use the profile's own `config.toml` for bootstrap
options. Desktop mode pins the root, subdirectories and loopback origin and
disables LAN discovery, HTTPS listeners, Iroh and mesh listeners. Other
Ferrofin deployments retain their normal network configuration.

Only an empty profile gets a new owner. Before the server starts, the launcher
atomically saves a random account ID and password in `local-owner.key` (0600 on
Unix, owner and SYSTEM access on Windows). Keep this file private, including
in backups. Removing it disables automatic sign-in for that library. Bluefin
never regenerates a lost key over an existing database or changes an existing
account's password. If setup is interrupted, relaunch Bluefin to resume with
the same key. Existing profiles and preconfigured installs keep manual sign-in.

GPUI receives `BLUEFIN_LOCAL_URL=http://127.0.0.1:<port>` and, for a local owner,
the directory path in `BLUEFIN_LOCAL_PROFILE`. Neither contains credentials.
Before using the key, GPUI checks the profile lock and a temporary lock for the
launcher's reserved port. It only completes first-run setup for the matching
random account.
At startup the child writes `BLUEFIN-DEVICE <uuid>` and a newline to its
private stdout pipe and flushes. Until the wizard completes, API requests
must present that same per-process UUID in the MediaBrowser DeviceId field.
Normal account authentication still applies. The launcher discards the
child's stdout. Keep stderr for diagnostics.

## Build a package

From the repository root with Rust, Python 3, the native GPUI development
libraries, libmpv and Ferrofin build dependencies installed, run

```sh
scripts/libjpeg-turbo.sh
python3 apps/bluefin-runtime/package.py /path/to/new/Bluefin
```

Use `--debug` for development. Supply `--runtime PATH` and/or `--gpui PATH`
to reuse binaries built for the same host. Use `--encoder-dir DIR` to include
matching ffmpeg and ffprobe binaries. Otherwise normal Ferrofin encoder
discovery applies. The staging script creates a native directory. It does
not install system libraries, sign an installer or bundle an OS runtime.

## Create a Linux preview archive

The [Linux launcher](linux/README.md) uses an isolated loopback network by
default. The optional `--online` switch applies to one launch. Use this
packager with a reviewed x86-64 pair from the same source as the two
Cargo lockfiles. It never executes the supplied binaries. It ships the two
executables, launcher, instructions, source references and notices. The
recipient installs the media tools and system libraries separately.

Use Python 3.11+, GNU binutils, grep, GNU tar, xz, the build's Rust toolchain
with rust-docs, and cargo-about 0.9.3. Prepare a public `SOURCE.txt` with
the corresponding source URLs, build commands and any local modifications.
Run these commands from the repository root with a fresh output directory.

```sh
cargo fetch --locked --manifest-path apps/bluefin-runtime/Cargo.toml
cargo fetch --locked --manifest-path apps/bluefin-gpui/Cargo.toml
python3 -B apps/bluefin-runtime/linux/notices.py /path/to/notices
python3 -B apps/bluefin-runtime/linux/package.py /path/to/out \
  --notices /path/to/notices --source-info /path/to/SOURCE.txt \
  --runtime /path/to/Bluefin/bluefin --gpui /path/to/Bluefin/bluefin-gpui
```

The packager strips symbols, selects the standard x86-64 loader and masks
absolute checkout and Cargo directory prefixes in diagnostic strings.
For additional build directories, repeat `--build-root /absolute/path`.
A reviewed repository rename of equal byte length can be applied with
`--previous-owner NAME`. The scanner catches some sensitive strings.
Review the complete archive and dependency notices before distribution.
Check both ELF dependency lists and glibc requirements against the Linux
README. Extract the archive into a fresh directory, verify its SHA-256 and
run the lifecycle test below with both `Bluefin/libexec/` binaries.
Launch the top-level `Bluefin/bluefin` with a disposable profile to check
the default network namespace. No command here signs or publishes a release.

## Test the lifecycle

Run the unit tests and build the debug launcher from the repository root.

```sh
cargo test --locked --manifest-path apps/bluefin-runtime/Cargo.toml
cargo build --locked --manifest-path apps/bluefin-runtime/Cargo.toml
python3 apps/bluefin-runtime/smoke.py apps/bluefin-runtime/target/debug/bluefin-runtime
```

The POSIX smoke test stages a disposable package and user profile, uses a
stand-in client to exercise setup, login, settings, restart and shutdown,
and checks that malformed handshakes and duplicate launches fail. To exercise
the GPUI owner flow, run `cargo test --locked --lib --no-run --manifest-path apps/bluefin-gpui/Cargo.toml`
and pass the resulting test executable to the smoke script with
`--owner-test PATH`. This checks first use, reopening, and recovery after
the server saves the password but before setup completes. On Linux
add `--gpui PATH` to also test the real native UI in headless mode, verify
the listening socket through procfs and check SIGTERM cleanup. Substitute
your target paths when using `CARGO_TARGET_DIR`.
