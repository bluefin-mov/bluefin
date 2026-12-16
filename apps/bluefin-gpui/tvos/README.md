# Bluefin GPUI on Apple TV

This development target shares the Rust view with the other GPUI builds.
UIKit supplies a window, Metal surface and remote input. Build with `OTHER_SWIFT_FLAGS='$(inherited) -DBLUEFIN_GPUI_FIRST'` to open GPUI
at launch. Pass `--native` to that build to open the Apple interface instead.
The regular development target opens the Apple interface first.
Choose **Settings → Experimental → Open Bluefin GPUI** or pass `--gpui` at
launch. Back from the navigation bar returns to the Apple interface.

The port uses the Apache-2.0 GPUI 0.3 UIKit backend from Zed. The build
script checks the SHA-256 of each downloaded crate, then applies the patches
in an isolated directory. The changes adapt the Apple target guards, embed
the event loop in the existing scene, remove unsupported mobile-only APIs,
and scale logical layout units for a TV while keeping native drawable size.
Remote gestures are translated once. The Metal view ignores indirect touches.

## Build on an Apple silicon Mac

Start with the Apple app prerequisites, including XcodeGen, the matching
Bluefin Apple core, and the legal resources build tool. Use Python 3.12 or
later. The Rust targets require building the standard library from source.
The script scopes the unstable build-std switch to its Cargo invocation.

```sh
rustup component add rust-src --toolchain 1.100.1
cd apps/bluefin-gpui
target=aarch64-apple-tvos-sim
export BLUEFIN_TV_GPUI_LIB="$(python3 tvos/build.py --target "$target" --output "$HOME/Library/Caches/BluefinTV" | tail -1)"
test -f "$BLUEFIN_TV_GPUI_LIB"
cd ../bluefin-apple
xcodegen generate --spec project-gpui-tv.yml
xcodebuild -project BluefinGPUITV.xcodeproj -scheme BluefinTV \
  -destination 'platform=tvOS Simulator,name=Apple TV' \
  BLUEFIN_TV_GPUI_LIB="$BLUEFIN_TV_GPUI_LIB" \
  BLUEFIN_RUST_LIB_DIR="$BLUEFIN_RUST_LIB_DIR" \
  BLUEFIN_LEGAL_RESOURCES_TOOL="$BLUEFIN_LEGAL_RESOURCES_TOOL" \
  BLUEFIN_LEGAL_FILELIST_DIR="$BLUEFIN_LEGAL_FILELIST_DIR" \
  test -only-testing:BluefinTVUITests/GPUIRemoteTests
```

Choose an installed simulator name. For hardware pass `--target aarch64-apple-tvos --release` to the build script to optimize image decoding and rendering. Use
the device core, a physical destination and a signing team. The XCTest runner
has its own signing identity requirement. A debug build also accepts
`--gpui --gpui-navigation-check` for a deterministic sequence through the key
dispatcher. That sequence avoids playback and changes no saved preferences.

### Include Top Shelf

For a development team with Keychain Sharing and a registered Top Shelf
extension, generate the combined project with
`xcodegen generate --spec project-gpui-shelf.yml` in the Apple app directory.
Use `-project BluefinGPUIShelf.xcodeproj` in the build command above. Sign
both targets with the same team. Verify that the built app contains
`PlugIns/BluefinTopShelf.appex` before installing it.

Place Bluefin in the first row of the Apple TV Home Screen. With Top Shelf
enabled, the signed-in library supplies carousel artwork and available local
trailers. To allow short previews from the videos themselves, turn on library
clips in the Apple TV Home Screen settings in the Apple interface. This
preference defaults to off.

### Test navigation and playback

The remote tests check that focus and page changes are visible, long-press
opens details, and Back returns to the existing Apple interface. Enable the
test scheme environment variable `BLUEFIN_LIVE_PLAYBACK=1` to exercise playback
from details using a public video. This optional check uses the network.
TV navigation choices and source preferences are saved in UserDefaults with
the same validation as the desktop profile. Private credentials stay separate.

The port is experimental. AVKit accepts HTTPS streams validated by the public
catalog. GPUI uses the signed-in library through temporary handles. Selecting a
library title opens the native player and closing it restores GPUI. The host
also presents Connect, text entry and the YouTube handoff. This
target does not bundle a local Ferrofin service. The TV uses a different
GPUI platform version from desktop and web, with an independent lockfile.
