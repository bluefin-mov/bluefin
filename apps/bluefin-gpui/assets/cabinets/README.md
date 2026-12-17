# Playback cabinets

The walnut portable and brushed metal stereo are original Bluefin renders. The Heritage television adapts [Television 01 by Gabriel Radić](https://polyhaven.com/a/Television_01) from Poly Haven under [CC0](https://polyhaven.com/license). A separate retaining ring surrounds the tube. The front badge carries the full Bluefin name in the dark palette. The rear plate uses a worn TUNR mark and the light Bluefin mark on the left, with the line “Model N. 7/9Mk59”. The renderer preserves the dimensions of the end caps and controls when it extends the rails.

The web client fetches local cabinet assets on demand. A Heritage television uses a WebP with a transparent opening and, when video textures are available, a GPU model. The mesh contains no program footage. The browser supplies the current frame. A stream that does not allow texture access keeps its native decoder surface with the projected glass and bezel. Turning the TV requires the GPU model.

The four original, AI-generated room backdrops are loaded independently of the cabinets. Den pairs with the Heritage set and pocket radios. Parlor pairs with the tabletop radio and classic CRT. Loft accompanies stereo receivers and Studio. Cinema accompanies the modern TV, projection and widescreen views. Each room has a calibrated furniture surface height. The display, controls, lighting and record sleeve are rendered separately at runtime.

## Mesh format

The first four bytes of heritage.bin spell BFTV. The following little-endian u32 gives the vertex byte count. Each triangle has three 16-byte vertices containing signed 16-bit XYZ coordinates in tenths of a millimeter, a signed 16-bit surface selector, normalized unsigned 16-bit UV coordinates and four signed normalized bytes for the normal and padding. The remaining bytes are a 2048 × 2048 WebP atlas of the cabinet. The mesh and atlas together must fit the packaged clients’ 512 KiB limit.

The tube has a 360 × 270 mm reference aperture. Its UVs project the 162 original glass triangles from a virtual deflection center 130 mm behind the model origin onto a plane 304 mm from that center. The fragment shader uses those UVs for the program and the scanline phase. When original field information is absent, the renderer estimates the line count from the decoded height. The model simulates a stable picture without interlaced flicker.

## Listening rooms

The framed *Nocturne* print reinterprets the original landscape under a full moon. The same WebP supplies both the flat player composition and the texture on a framed canvas inside the 3D room. The room scenes use four furnishing schemes, each shared by related cabinets. The display, speaker cabinets, console, architectural details, light sources and record sleeve are built in Rust. The browser room shares the WebGPU device and queue with the player. The same geometry runs on WebGL2 for fallback and WebXR. Both paths use the original decoder.

Each seated environment uses one on-demand 2:1 WebP panorama. Den, Parlor, Loft and Cinema extend the original stills. The auditorium extends the Blender stage and the OLED lounge is an original design. The six panoramas, waterfront and tabletop detail are AI-generated. A calibrated perspective projection gives the table, vase, flowers, shadows and reflections a shared high-resolution material when viewed up close. The waterfront is a separate, independently lit arc seen through the window openings. The camera rotates about the calibrated seat. The OLED view projects its photograph onto a depth mesh computed from the room solids. The other panoramas use a sphere. The cabinet and screen have independent geometry. Perimeter lights use regions of the decoded picture. The OLED alcove has dedicated masks for its plaster wall, coves, panels and console.

The optional furnishings.bin pack starts with BFK3. It stores six WebP images, each prefixed by its little-endian u32 byte length. These contain the Blender auditorium render, the baked light response, the surface maps adapted from [Dark Wood](https://polyhaven.com/a/dark_wood) under [CC0](https://polyhaven.com/license), the stage projection, the original cabinet render atlas and the OLED light transfer map. The remaining BFK1 section contains ten indexed meshes. Each mesh has little-endian u32 vertex and index counts, 14-byte vertices (XYZ in 1/5000 m units, signed normal, atlas tile and unorm16 UV) and u16 triangle indices. The rest is a 4 × 4 WebP atlas. The props were reduced and repacked from these [Poly Haven CC0](https://polyhaven.com/license) assets, in file order.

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


### OLED light transport

The offline Rust renderer in `src/space/bake.rs` uses the same walls, ceiling, speakers, console, rug, table and upholstery as the fixed-seat mesh. It integrates the visible area of six screen regions and one additional diffuse bounce, with occlusion on each path. The 512 × 512 map stores the top and bottom halves of the screen vertically. RGB stores the left, middle and right coefficients with square-root encoding. The shaders combine those weights with the decoded frame. The 16∶9 reference panel is area-scaled for other formats. Reflections are approximations. Switching to free movement uses a separate walkable set.

Rebuild the sixth length-prefixed entry from the app directory using the following commands. The intermediate files stay outside the source tree.

```sh
scratch=$(mktemp -d)
rustc --edition=2024 --test -O src/space/bake.rs -o "$scratch/check"
"$scratch/check"
rustc --edition=2024 -O src/space/bake.rs -o "$scratch/bake"
"$scratch/bake" > "$scratch/transport.ppm"
ffmpeg -i "$scratch/transport.ppm" -codec:v libwebp -quality 98 -compression_level 6 "$scratch/transport.webp"
```
