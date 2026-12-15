# Bluefin GPUI

An experimental desktop and browser app built from one Rust view. The production apps are still the default.
This target uses [Mesa Hills Research’s GPUI fork](https://github.com/mesa-hills-research/gpui)
for the desktop and WebAssembly platform implementations.

The first screen reads the existing local source preferences and the reviewed
public catalog. It can display and search the included films, music, radio and TV
stations without a Bluefin account. No test server, token or private library is
compiled into the app. Selecting a title checks its source preference again before
starting playback. The desktop uses Bluefin's existing libmpv service. The web
build uses a browser media element with native controls, so HLS requires browser
support. Arrow keys move through items, Tab switches to navigation, Enter plays
and Escape returns. In Search, type a title or artist and use Backspace to edit.

## Run on desktop

Use a recent Rust toolchain, libmpv and the platform development libraries for
GPUI. Linux uses X11, xkbcommon, xkbcommon-x11, fontconfig and a WGPU adapter.
Run these commands from this directory.

```sh
cargo run --locked
cargo run --locked -- --television
cargo test --locked --lib
```

The optional rendering test runs without a display using a WGPU adapter. It
checks the aspect ratio and content of the light and dark captures.

```sh
mkdir -p /tmp/bluefin-renders
BLUEFIN_RENDER_DIR=/tmp/bluefin-renders cargo test --locked --features render-tests --lib capture_layouts -- --ignored
```

## Build for the web

Install the wasm32-unknown-unknown target for nightly and wasm-bindgen-cli 0.2.126.
The single-threaded web host does not require shared memory. Deploy the contents
of the output directory together on a secure origin that serves WebAssembly.

```sh
cargo +nightly build --locked --profile web-release --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir dist target/wasm32-unknown-unknown/web-release/bluefin_gpui.wasm
cp index.html dist/
cp ../bluefin-universal/assets/legal/font-notices.txt dist/
```

## Coverage

The app currently has no connected library session, guide, requests, pairing,
sports, downloads, Sing, background transport or mobile text input. TV mode
exercises navigation on a desktop. Native TV and mobile builds still use the
existing app hosts. The GPUI sidebar approximates translucency with gradients.
The system Liquid Glass effect is available in the Apple app.

## Credits

The following unchanged thumbnails are from Blender Foundation films licensed under
[Creative Commons Attribution 3.0](https://creativecommons.org/licenses/by/3.0/).

* [Big Buck Bunny](https://peach.blender.org/about/) © 2008 Blender Foundation
  ([source image](https://studio.blender.org/files/public/thumbnail/92/96/9296b1255fff3ef0e25da43f70616349_m.webp)).
* [Sintel](https://durian.blender.org/about/) © 2010 Blender Foundation
  ([source image](https://durian.blender.org/wp-content/uploads/2010/05/sintel_watchonline.jpg)).

The web build embeds Ubuntu Light. See the [font notices](../bluefin-universal/assets/legal/font-notices.txt).
