# Bluefin GPUI on Apple TV

This development target shares the Rust view with the other GPUI builds.
UIKit supplies a window, Metal surface and remote input. Build with `OTHER_SWIFT_FLAGS='$(inherited) -DBLUEFIN_GPUI_FIRST'` to open GPUI
at launch. Pass `--native` to that build to open the Apple interface instead.
The regular development target opens the Apple interface first.
Choose **Settings → Experimental → Open Bluefin GPUI** or pass `--gpui` at
launch. Back returns to the previous view or the navigation bar. From another tab, Back on the bar returns to Home. At the Home root, tvOS handles Back.

The port uses the Apache-2.0 GPUI 0.3 UIKit backend from Zed. The build
script checks the SHA-256 of each downloaded crate, then applies the patches
in an isolated directory. The changes adapt the Apple target guards, embed
the event loop in the existing scene, remove unsupported mobile-only APIs,
and scale logical layout units for a TV while keeping native drawable size.
UIKit sends button and gesture events to a single focusable view. The
tvOS-only GPUI patch records button bounds, actions and enclosing scroll
handles during paint. The focus outline, directional movement and Select
use the same set of controls. The Metal view ignores indirect touches.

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
  test -only-testing:BluefinTVTests/GPUIRemoteInputTests \
       -only-testing:BluefinTVUITests/GPUIRemoteTests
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

Use Right to enter a section from the sidebar or Down from the top bar.
A short direction press takes one step. Hold to repeat and release to stop.
Reduce Motion disables continued movement after lifting a finger. Select
opens the outlined control. Hold Select on a poster for details. To move a
section, open More, choose Edit and select the arrows. Back leaves Edit.

The Debug UI tests use XCUIRemote and check UIKit focus and the actual
painted control on each page. They cover every section in More, returning
to scrolled rows, the Guide toolbar, both navigation layouts, keyboard
dismissal, Connect and returning from the system Home Screen. The input
tests also supply touch samples for swipes and cancellation. Enable the
test scheme environment variable `BLUEFIN_LIVE_PLAYBACK=1` to check that
a public video plays, pauses, resumes and returns to the original button.

The Debug argument `--gpui-remote-test` keeps changes to public preferences
in memory and reports control identifiers for the test session. An existing
signed-in library can still be visible. Use a disposable profile for captures.

TV navigation choices and source preferences are saved in UserDefaults with
the same validation as the desktop profile. Private credentials stay separate.

The port is experimental. AVKit accepts HTTPS streams validated by the public
catalog. GPUI uses the signed-in library through temporary handles. Selecting a
library title opens the native player and closing it restores GPUI. The host
also presents Connect, text entry and the YouTube handoff. This
target does not bundle a local Ferrofin service. The TV uses a different
GPUI platform version from desktop and web, with an independent lockfile.
