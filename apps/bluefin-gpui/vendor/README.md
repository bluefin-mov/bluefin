# Bluefin GPUI changes

The desktop and WebAssembly builds use the library sources of
[mhr-gpui 0.2.1](https://github.com/mesa-hills-research/gpui/tree/70ab58a7f502a2fc49aef04a886be5cff7e66101/crates/gpui)
under Apache-2.0. The original crates.io archive has SHA-256
`e169844515392e9b0ad7c237f97db6790122a56c1222c0f07dd0c36be3a7b440`.
The package includes the library, build script, resources, documentation
and license. The manifest omits standalone test and example targets.

* gestures.rs lets a new drag interrupt inertia and choose its own axis.
* window.rs tracks which scroll area moved, so controls outside that area
  can be activated on the first tap during inertia.
* elements/div.rs reports the moving area and bounds the scroll offset
  immediately, including during a fast change in direction.

Keep the path override at the workspace root so the platform and application
link the same GPUI. To verify an upgrade, run the render tests in the parent
directory and the Apple WebKit host tests with the newly packaged Wasm.
The tvOS port uses the separate UIKit backend in tvos, sharing the Bluefin view.
