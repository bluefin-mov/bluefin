# Playback cabinets

The walnut portable and brushed metal stereo are original Bluefin renders. The Heritage television adapts [Television 01 by Gabriel Radić](https://polyhaven.com/a/Television_01) from Poly Haven under [CC0](https://polyhaven.com/license). A separate retaining ring surrounds the tube. The front badge carries the full Bluefin name in the dark palette. The rear plate uses a worn TUNR mark and the light Bluefin mark on the left, with the line “Model N. 7/9Mk59”. The renderer preserves the dimensions of the end caps and controls when it extends the rails.

The web client fetches local cabinet assets on demand. A Heritage television uses a WebP with a transparent opening and, when video textures are available, a GPU model. The mesh contains no program footage. The browser supplies the current frame. A stream that does not allow texture access keeps its native decoder surface with the projected glass and bezel. Turning the TV requires the GPU model.

The four original, AI-generated room backdrops are loaded independently of the cabinets. Den pairs with the Heritage set and pocket radios. Parlor pairs with the tabletop radio and classic CRT. Loft accompanies stereo receivers and Studio. Cinema accompanies the modern TV, projection and widescreen views. Each room has a calibrated furniture surface height. The display, controls, lighting and record sleeve are rendered separately at runtime.

## Mesh format

The first four bytes of heritage.bin spell BFTV. The following little-endian u32 gives the vertex byte count. Each triangle has three 16-byte vertices containing signed 16-bit XYZ coordinates in tenths of a millimeter, a signed 16-bit surface selector, normalized unsigned 16-bit UV coordinates and four signed normalized bytes for the normal and padding. The remaining bytes are a 2048 × 2048 WebP atlas of the cabinet. The mesh and atlas together must fit the packaged clients’ 512 KiB limit.

The tube has a 360 × 270 mm reference aperture. Its UVs project the 162 original glass triangles from a virtual deflection center 130 mm behind the model origin onto a plane 304 mm from that center. The fragment shader uses those UVs for the program and the scanline phase. When original field information is absent, the renderer estimates the line count from the decoded height. The model simulates a stable picture without interlaced flicker.

## Listening rooms

The framed *Nocturne* print reinterprets the original landscape under a full moon. The same WebP supplies both the flat player composition and the texture on a framed canvas inside the 3D room. The room scenes use four furnishing schemes, each shared by related cabinets. The display, speaker cabinets, console, architectural details, light sources and record sleeve are built in Rust. WebGL2 supplies a shared rendering path for the interactive view and WebXR. Neither requires a second media stream.

The optional furnishings.bin asset starts with BFK1 and contains ten indexed meshes. Each mesh has little-endian u32 vertex and index counts, 14-byte vertices (XYZ in 1/5000 m units, signed normal, atlas tile and unorm16 UV) and u16 triangle indices. The rest is a 4 × 4 WebP atlas. The props were reduced and repacked from these [Poly Haven CC0](https://polyhaven.com/license) assets, in file order.

- [ArmChair 01](https://polyhaven.com/a/ArmChair_01)
- [mid century lounge chair](https://polyhaven.com/a/mid_century_lounge_chair)
- [sofa 02](https://polyhaven.com/a/sofa_02)
- [GreenChair 01](https://polyhaven.com/a/GreenChair_01)
- [side table 01](https://polyhaven.com/a/side_table_01)
- [Rockingchair 01](https://polyhaven.com/a/Rockingchair_01)
- [potted plant 02](https://polyhaven.com/a/potted_plant_02)
- [desk lamp arm 01](https://polyhaven.com/a/desk_lamp_arm_01)
- [industrial wall lamp](https://polyhaven.com/a/industrial_wall_lamp)
- [round wooden table 01](https://polyhaven.com/a/round_wooden_table_01)
