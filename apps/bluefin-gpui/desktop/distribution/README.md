# Building the Bluefin desktop preview

The ZIP includes Electron, Bluefin's app code, native helpers and notices.
Extract the whole folder. Open Bluefin on Linux, Bluefin.exe on Windows,
or Bluefin.app on macOS. On a Mac you can move Bluefin.app to Applications.
A network connection to bluefin.mov is required. Do not disable platform
protections if the preview is blocked. These builds have no verified
publisher, and the macOS signatures are ad hoc.

## Inputs

Work from the repository root in a clean source tree. Build tools are only
needed by the packager. Use Python 3.11 or later, a Rust toolchain with
edition 2024 support and the rust-docs component, and a linker for the
chosen target. The Mac build needs Xcode command line tools. Windows
resource editing uses Node 22.12+ with the locked build dependencies.

Choose a matching Electron release from
[Electron 45.8.2](https://github.com/electron/electron/releases/tag/v45.8.2).
Keep its original file name. The packager verifies the entire ZIP against
electron-sha256.json before extraction. The digests come from checksums.json
in the published electron@45.8.2 npm package.

| Electron suffix | Rust target |
| --- | --- |
| linux-x64 | x86_64-unknown-linux-gnu |
| linux-arm64 | aarch64-unknown-linux-gnu |
| win32-x64 | x86_64-pc-windows-gnu |
| win32-arm64 | aarch64-pc-windows-gnullvm |
| darwin-arm64, darwin-x64 | aarch64-apple-darwin and x86_64-apple-darwin |

## Build and package

The following Bash example builds the Linux x64 preview. Set WORK to a
fresh directory outside the checkout containing the downloaded runtime ZIP.
Install the Rust target first. On Linux, build both helpers for X11 and
Wayland. A build without the Wayland helper leaves Wayland input unavailable.

```bash
set -eu
desktop="$PWD/apps/bluefin-gpui/desktop"
tools="$desktop/distribution"
platform=linux-x64
triple=x86_64-unknown-linux-gnu
export CARGO_TARGET_DIR="$WORK/target"
export RUSTFLAGS="--remap-path-prefix=$PWD=/bluefin --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$(rustc --print sysroot)=/rust"
mkdir "$WORK/bin"
for component in host wayland; do
  cargo build --release --locked --target "$triple" --manifest-path "$desktop/$component/Cargo.toml"
  cp "$CARGO_TARGET_DIR/$triple/release/bluefin-remote-$component" "$WORK/bin/"
done
python3 "$tools/notices.py" "$triple" "$WORK/notices" --wayland
```

For Windows use the corresponding platform and triple, compile only host,
copy bluefin-remote-host.exe, and omit --wayland. If you cross-link with Zig,
pass --zig-root pointing at its distribution directory to notices.py. Run
`npm ci --prefix "$tools" --ignore-scripts` for Windows packaging. Keep
node_modules out of source releases.

For macOS use the same desktop, tools and WORK variables, set platform
to darwin-arm64 or darwin-x64, and replace the Linux build with the commands
below. The native helper has no crate dependencies on macOS. Both Mac
packages include a universal helper and a CPU-specific runtime.

```bash
mkdir "$WORK/bin"
for cpu in aarch64 x86_64; do
  rustc --edition 2024 --crate-name bluefin_remote_host -O -C strip=symbols \
    --remap-path-prefix "$PWD=/bluefin" --remap-path-prefix "$(rustc --print sysroot)=/rust" \
    --target "$cpu-apple-darwin" "$desktop/host/src/main.rs" -o "$WORK/$cpu"
done
lipo -create "$WORK/aarch64" "$WORK/x86_64" -output "$WORK/bin/bluefin-remote-host"
codesign --force --sign - --timestamp=none "$WORK/bin/bluefin-remote-host"
python3 "$tools/notices.py" aarch64-apple-darwin "$WORK/notices"
```

Run the packager for the chosen platform. On macOS it signs and verifies
the app bundle using the ad hoc identity. Each run stages files in a fresh
directory, uses sorted entries, fixed timestamps and explicit Unix modes,
and preserves the runtime's framework links. Different toolchains, signing
tools or compression libraries can change the final digest.

```bash
python3 "$tools/package.py" "$WORK/electron-v45.8.2-$platform.zip" \
  "$WORK/bin" "$WORK/notices" "$WORK/out"
```

Add --stage-only for a test directory instead of a ZIP. The packager
disables Electron's RunAsNode, NODE_OPTIONS, Node inspector and extra
file-protocol privileges and enables cookie encryption. The app is unpacked
so ASAR-only loading and ASAR integrity checks are disabled. Chromium
sandbox support must be available on the target OS.

Before sharing, check the executable on a clean target desktop and verify
screen selection, approval, cancellation and session end. Inspect the ZIP
and publish the matching source tree as Bluefin-Source.tar.gz alongside it.
The source must include the desktop directory, lockfiles, LICENSE and
apps/bluefin-apple/Mac/Resources/Assets.xcassets/BluefinMacIcon.appiconset.
