# Bluefin GPUI

An experimental desktop and browser app built from one Rust view. The production apps are still the default.
This target uses [Mesa Hills Research’s GPUI fork](https://github.com/mesa-hills-research/gpui)
for the desktop and WebAssembly platform implementations.

The shared surface reads the production device source preferences and reviewed
public catalog. Home, Movies, Music, Books, Audiobooks, Live TV, Search and
Sources use real catalog identities. Discover presents artwork-led shelves grouped
by source, artist or book format. Artist cards open the artist's tracks; audiobook
cards open their complete chapter list. All titles keeps the sorted, filterable
list available on every media page. The first four navigation destinations are
pinned; More opens every destination and saves a new order with its arrow
controls. Keyboard users can select a destination with arrows and Enter, and
reorder More with Alt–Up/Down.

Search accepts platform text input, IME composition and paste. Results match
titles, creators, categories, descriptions and sources, with category/source
filters and featured, title or creator sorting. Selecting a row opens its credits
and publisher page; its action button plays, reads, opens every supplied
chapter, or visits the source as permitted by that exact catalog entry.

Books and Audiobooks have separate destinations. Search covers both formats and includes loaded titles. Opening either destination
loads Internet Archive editions, with subject filters and paging up to 120
works per format. Selecting a remote work opens its publisher page. The GPUI
app fetches up to three covers at a time and cancels pending loads when leaving
the shelf. The cover service accepts only an exact Archive work identifier.
It requests the publisher's thumbnail from a fixed host and limits JPEGs to
256 KiB. The browser needs the corresponding Bluefin public service.
Live TV opens the programme guide. Choose Explore TV & radio or press Right to
browse channels and stations, then press Left to return to the guide.
United States eligibility is explicit in
Sources. The two fixed reviewed Gutenberg text editions can be read in-app:
the source client verifies the complete edition and its digest, retains every
byte and credit, and paginates at UTF-8 boundaries. Other text editions open their
publisher page. Reviewed LibriVox works expose all supplied chapters in order,
with previous/next chapter controls during playback.

Selecting a title checks its source preference again. Source, master library,
content-country and live-TV choices are editable and persist in the production
preference stores. No test server, token or private library is compiled into the
app. The desktop uses Bluefin's existing libmpv service. The web build uses a
browser media element with native controls, so HLS requires browser support.
Browser full-text reads and the guide use the existing anonymous
`/Bluefin/Public/v1/read` service on the app's origin; a static-only host reports
that the service is unavailable and still offers the publisher page. Native
reads use the existing bounded Rust clients. Guide rows always identify known
live channels, and missing schedules are shown as unavailable.

Arrow keys move through titles, Tab switches to navigation, Enter activates a
title and Escape returns. `/` or Ctrl/Cmd–F opens Search. In Search, Escape,
Enter or Down finishes editing. More, Sources and Guide also support arrow and
Enter navigation. In the reader, Left/Right changes pages.

## Run on desktop

Use a recent Rust toolchain, libmpv and the platform development libraries for
GPUI. Linux uses X11, xkbcommon, xkbcommon-x11, fontconfig and a WGPU adapter.
Run these commands from this directory.

```sh
cargo run --locked
cargo run --locked -- --television
cargo test --locked --lib
cargo test --locked --features render-tests --lib
```

The optional rendering test runs without a display using a WGPU adapter. It
checks the dimensions, content, initial scroll position and background pixels
of 22 captures across light and dark layouts at 1×, 2× and 3×. Optional
publisher tests verify a full text, two pages of each format and decoded covers.
Set `BLUEFIN_RENDER_PUBLISHER=1` to include real publisher data in the two
desktop book captures.

```sh
cargo test --locked --lib publisher_ -- --ignored
mkdir -p /tmp/bluefin-renders
BLUEFIN_RENDER_DIR=/tmp/bluefin-renders cargo test --locked --features render-tests --lib capture_layouts -- --ignored
```

## Keep the texture consistent

The checked-in PNGs in `../bluefin-universal/assets/material` are the shared
backgrounds and selection tint. Each texel covers one physical pixel. Stretching
the image to fit a view makes the grain look cloudy on large screens.
The material test compares the Apple and Android copies byte for byte and
checks the median colors, local brightness and tile edges.

Normal builds need no reference images. To recalibrate with the four original
1254 × 1254 light and dark PNGs, run `cargo run --locked --example material --`
followed by all four paths. The generator samples only the blank margins,
removes local shading, and limits brightness changes to one sRGB step.
Periwinkle uses the dark grain over the wordmark color. Regenerate the
platform icons on macOS with `swift ../bluefin-apple/tools/DrawIcon.swift --all`
followed by the path to a staging directory. Review the generated assets
before replacing the checked-in icons.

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

The app remains an experimental migration target. Remote paging covers Books and
Audiobooks. Other media currently use the reviewed starter catalog. It has no connected
private library session, requests, pairing, sports, downloads, Sing, background
transport or persistent reading progress. Full native mobile and TV builds still
use the existing production hosts; TV mode here exercises a desktop layout and
keyboard navigation. Browser IME and touch behavior still need testing on physical
mobile devices. The GPUI sidebar approximates translucency with gradients; native
Apple Liquid Glass remains in the Apple app. These builds do not replace any
production launcher.

The render suite captures desktop, phone, TV, landscape, dark, Movies, Music,
Books, Audiobooks, All titles, Live, Guide, More, Sources and Search layouts. Policy tests cover source switches, removals,
territory gating, native playback admission, source-preserving search, full-book
pagination and Unicode input. A GPUI interaction test exercises remote navigation
and the platform input handler without writing device preferences.

## Credits

The Big Buck Bunny and Sintel thumbnails are from Blender Foundation films licensed under
[Creative Commons Attribution 3.0](https://creativecommons.org/licenses/by/3.0/).

* [Big Buck Bunny](https://peach.blender.org/about/) © 2008 Blender Foundation
  ([source image](https://studio.blender.org/files/public/thumbnail/92/96/9296b1255fff3ef0e25da43f70616349_m.webp)).
* [Sintel](https://durian.blender.org/about/) © 2010 Blender Foundation
  ([source image](https://durian.blender.org/wp-content/uploads/2010/05/sintel_watchonline.jpg)).

The web build embeds Ubuntu Light. See the [font notices](../bluefin-universal/assets/legal/font-notices.txt).

* [Spring](https://commons.wikimedia.org/wiki/File:Spring_-_Blender_Open_Movie.webm)
  © Blender Foundation, directed by Andy Goralczyk, CC BY 4.0. The bundled
  [publisher thumbnail](https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a5/Spring_-_Blender_Open_Movie.webm/960px-Spring_-_Blender_Open_Movie.webm.jpg)
  is supplied by Wikimedia Commons.
* The two Pride and Prejudice audiobook covers are supplied by LibriVox
  volunteers and identified by its reviewed catalog as public domain in the
  United States. They appear only with the eligible audiobook work:
  [collaborative recording](https://archive.org/download/pride_and_prejudice_librivox/Pride_Prejudice_1104.jpg)
  and [solo recording](https://archive.org/download/solo_pride_librivox/Pride_Prejudice_Solo_1108.jpg).

Items without reviewed artwork use a typographic source or artist tile. They do
not acquire invented covers, album identities or media permissions.
