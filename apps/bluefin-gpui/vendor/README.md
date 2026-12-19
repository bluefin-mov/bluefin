# Bluefin GPUI changes

The desktop and WebAssembly builds use the library sources of
[mhr-gpui 0.2.1](https://github.com/mesa-hills-research/gpui/tree/70ab58a7f502a2fc49aef04a886be5cff7e66101/crates/gpui)
under Apache-2.0. The original crates.io archive has SHA-256
`e169844515392e9b0ad7c237f97db6790122a56c1222c0f07dd0c36be3a7b440`.
The package includes the library, build script, resources, documentation
and license. The manifest omits standalone test and example targets.

* gestures.rs lets a new drag interrupt inertia and choose its own axis.
  Browser contacts carry the age of the pointer sample into velocity
  estimation. Widely spaced motion can still glide after release, while
  a stationary hold or a small nudge after a pause clears the old velocity.
* window.rs tracks which scroll area moved, so controls outside that area
  can be activated on the first tap during inertia.
* elements/div.rs reports the moving area and bounds the scroll offset
  immediately, including during a fast change in direction.

Keep the path override at the workspace root so the platform and application
link the same GPUI. To verify an upgrade, run the render tests in the parent
directory and the Apple WebKit host tests with the newly packaged Wasm.
The tvOS port uses the separate UIKit backend in tvos, sharing the Bluefin view.

## Browser and GPU

The web and wgpu crates come from the same mhr-gpui 0.2.1 release and retain
their Apache-2.0 licenses. Original crates.io SHA-256 checksums follow.

* mhr-gpui-web — `6a0ace3af59a39260c636277d8271ac49354b8198c5e5bc8f6f3edd73935fe49`
* mhr-gpui-wgpu — `08225d7d6dea3c26726b1a575007f0ca79820b9e2fc0fb116d50301344931ba9`

The web host measures the backing surface in device pixels, preserving
logical coordinates for layout and pointer events. The renderer shares its
continuous corner profile between masks, borders and clear glass. Capsules
and circles retain circular ends. The glass pass refracts a bounded copy of
the scene under each floating group. The Canvas renderer uses a clipped
magnification. Surfaces without copy support keep the neutral rim. A local
shadow protects title contrast on wide art without dimming the entire image.
An empty SVG layout skips atlas allocation until the next measured frame.
The GPU clips color images before rasterization and interpolates the original
texture coordinates. Flat fills bypass the general shape path. The glass pass
uses nine symmetric samples on the control rectangle only.

Raw contact listeners run before gesture recognition. The reader and the
sliding navigation strip claim only contacts beginning inside their bounds
and track the original pointer IDs through release or cancellation. Unclaimed
contacts continue to the existing recognizer. Keep this hook together with
the MouseEvent implementation for TouchEvent when rebasing the GPUI fork.
