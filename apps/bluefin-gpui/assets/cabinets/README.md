# Playback cabinets

The walnut portable and brushed metal stereo are original Bluefin renders. The Heritage television adapts [Television 01 by Gabriel Radić](https://polyhaven.com/a/Television_01) from Poly Haven under [CC0](https://polyhaven.com/license). A separate retaining ring surrounds the tube. The front badge carries the full Bluefin name in the dark palette. The rear plate uses a worn TUNR mark and a small fin in the light palette, preserving the original model number. The renderer preserves the dimensions of the end caps and controls when it extends the rails.

The web client fetches local cabinet assets on demand. A Heritage television uses a WebP with a transparent opening and, when video textures are available, a GPU model. The mesh contains no program footage. The browser supplies the current frame. A stream that does not allow texture access keeps its native decoder surface with the projected glass and bezel. Turning the TV requires the GPU model.

## Mesh format

The first four bytes of heritage.bin spell BFTV. The following little-endian u32 gives the vertex byte count. Each triangle has three 16-byte vertices containing signed 16-bit XYZ coordinates in tenths of a millimeter, a signed 16-bit surface selector, normalized unsigned 16-bit UV coordinates and four signed normalized bytes for the normal and padding. The remaining bytes are a 2048 × 2048 WebP atlas of the cabinet. The mesh and atlas together must fit the packaged clients’ 512 KiB limit.

The tube has a 360 × 270 mm reference aperture. Its UVs project the 162 original glass triangles from a virtual deflection center 130 mm behind the model origin onto a plane 304 mm from that center. The fragment shader uses those UVs for the program and the scanline phase. When original field information is absent, the renderer estimates the line count from the decoded height. The model simulates a stable picture without interlaced flicker.
