# Bluefin Remote browser host packages

[Setup and removal](README.txt) use the browser's own capture UI, the
existing extension and the existing Rust input host. The ZIP includes no
browser runtime. The Rust setup executable never launches a browser,
starts capture, starts a service or registers itself on first run.

The only installation operation is an explicit `register chrome` or
`register chromium`. It checks the extension files and SHA-256 of the
matching host, then creates a current-user Native Messaging manifest
for one extension ID and one absolute executable path. Linux uses the
XDG configuration directory, macOS uses Application Support, and Windows
uses LocalAppData plus the selected browser's HKCU registry value.
Removal requires the exact manifest this copy would write. On Windows
only the matching default value is removed. Empty directories and empty
registry keys can remain. The checksum detects mixed or damaged packages.
It cannot authenticate a download or protect a folder modified after setup.

## Build

Use a trusted checkout or the included source tree. From its root, set
`OUT` to a writable directory outside the sources. Use Python 3.11+,
a current stable Rust toolchain with the target libraries, rust-docs
and a target linker. Builds use each project's Cargo.lock. Cargo may
download the locked crates. With the crates already cached, set
`CARGO_NET_OFFLINE=true`. To reuse build outputs, set `CARGO_TARGET_DIR`
outside the checkout. The commands below use Bash.

```sh
tools=apps/bluefin-gpui/desktop/rust-host
python3 "$tools/package.py" source "$OUT"
python3 "$tools/package.py" linux-x64 "$OUT"
python3 "$tools/test.py" "$OUT/Bluefin-Remote-linux-x64.zip"
```

The other targets are `linux-arm64`, `windows-x64`, `windows-arm64` and
`macos`. The first four use x86_64-unknown-linux-gnu,
aarch64-unknown-linux-gnu, x86_64-pc-windows-gnu and
aarch64-pc-windows-gnullvm respectively. For macOS, build on a Mac with
Xcode command line tools and both aarch64-apple-darwin and
x86_64-apple-darwin. The packager combines and ad hoc signs each
universal executable before computing its final checksum.

For the GNU targets, a Linux packager can supply `--zig-root "$ZIG_ROOT"`
where the directory contains Zig 0.14.1, its lib directory and LICENSE.
Use LLVM's llvm-dlltool for Windows and ld.lld for ARM64 Linux. The
optional linker adapter uses Zig's runtimes and preserves the A53
workaround. The packager copies the associated notices too. The default
native build uses the target toolchain. Review any extra runtime libraries
and their redistribution terms before distributing a customized build.

## Verify

```sh
cargo test --locked --manifest-path apps/bluefin-gpui/desktop/host/Cargo.toml
cargo clippy --locked --manifest-path "$tools/Cargo.toml" --all-targets -- -D warnings
python3 "$tools/test.py" "$OUT"/Bluefin-Remote-*.zip
```

The package tests compare the extension and embedded source with the build
inputs and check the ZIP contents, architecture and checksums. On Linux
and macOS they exercise matching native setup executables with temporary
home directories. Windows package checks are static to avoid writing to
the real registry. Use a disposable Windows account for manual setup tests.
In a full checkout, run `node --test apps/bluefin-gpui/tests/desktop-host.test.mjs`
to exercise the extension's sender restrictions, approval and teardown.
A host test in a real browser is still required to qualify a desktop.
Keep the source, lockfiles, license and notices with each build.
