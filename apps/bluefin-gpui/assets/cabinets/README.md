# Playback cabinets

The walnut portable and brushed metal stereo are original Bluefin renders. The Heritage television adapts [Television 01 by Gabriel Radić](https://polyhaven.com/a/Television_01) from Poly Haven under [CC0](https://polyhaven.com/license). A separate retaining ring surrounds the tube. The front badge carries the full Bluefin name in the dark palette. The rear plate uses a worn TUNR mark and the light Bluefin mark on the left, with the line “Model N. 7/9Mk59”. The renderer preserves the dimensions of the end caps and controls when it extends the rails.

The web client fetches local cabinet assets on demand. A Heritage television uses a WebP with a transparent opening and, when video textures are available, a GPU model. The mesh contains no program footage. The browser supplies the current frame. A stream that does not allow texture access keeps its native decoder surface with the projected glass and bezel. Turning the TV requires the GPU model.

The four original, AI-generated room backdrops are loaded independently of the cabinets. Den pairs with the Heritage set and pocket radios. Parlor pairs with the tabletop radio and classic CRT. Loft accompanies stereo receivers and Studio. Cinema accompanies the modern TV, projection and widescreen views. Each room has a calibrated furniture surface height. The display, controls, lighting and record sleeve are rendered separately at runtime.

## Mesh format

The first four bytes of heritage.bin spell BFTV. The following little-endian u32 gives the vertex byte count. Each triangle has three 16-byte vertices containing signed 16-bit XYZ coordinates in tenths of a millimeter, a signed 16-bit surface selector, normalized unsigned 16-bit UV coordinates and four signed normalized bytes for the normal and padding. The remaining bytes are a 2048 × 2048 WebP atlas of the cabinet. The mesh and atlas together must fit the packaged clients’ 512 KiB limit.

The tube has a 360 × 270 mm reference aperture. Its UVs project the 162 original glass triangles from a virtual deflection center 130 mm behind the model origin onto a plane 304 mm from that center. The fragment shader uses those UVs for the program and the scanline phase. When original field information is absent, the renderer estimates the line count from the decoded height. The model simulates a stable picture without interlaced flicker.

## Listening rooms

The Den uses physical room geometry and metre-scale wall, carpet and furniture finishes. A standalone AI-generated landscape in `moon-print.webp` supplies the framed print. The original den panorama is retained for reference. Parlor, Loft, Cinema and OLED use individual material samples from their reference images. Each surface has its own UV chart. The geometry, camera and depth buffer are shared across seated playback, walking and WebXR. WebGPU uses the player's device and queue. WebGL2 uses the same meshes and decoder. The flat player remains available.

The rooms use metre coordinates with Y up. The design reconstructs visible objects and estimates hidden surfaces. Some decorations remain in their material charts. The OLED windows look out onto separate building faces, sides, roofs and water in forced perspective. The generated waterfront supplies cloud and water detail. The tabletop uses a separate still life. The speaker battens, cases, cabinet doors, fabric folds, books and glassware occlude one another. The screen is an independent mesh. The Den's crochet and cane take their colour from the reference. Small Cycles renders of modelled stitches and woven strips add fine relief. The visible pattern guides the estimated stitch spacing. The 156 LP sleeves in the Den and 150 in the Loft have separate spines, jackets and edge faces. The speaker drivers have recessed cones, rubber suspension, dust caps and alloy rims with separate reflectance and roughness values.

The auditorium uses a separate square material atlas under the existing `auditorium-360.webp` host resource name. Its four generated swatches cover velvet, stitched mohair, a gilt cornice and inlaid walnut. The mesh supplies their depth. The curtain tracks, lens frustum and moving masks use the decoded aperture. The house dimmer passes through half light as the curtains open, leaving aisle markers lit during playback. The baked screen response and GPU frame samples approximate reflected light. A display-only decoder can supply a diffuse wash via the compositor but cannot supply a sampled lens image.

### Optional pack

The four-byte header is BFK6. All sizes, counts and indices are little-endian. Seven WebP images follow, each prefixed by its u32 byte count. In order these are the flat auditorium, Bluefin labels, [Dark Wood](https://polyhaven.com/a/dark_wood) maps from Poly Haven under [CC0](https://polyhaven.com/license), cabinet artwork, OLED screen transfer, the six Cycles views and the weave swatches.

The next u32 gives the byte size of the Blender library. Each template has u16 vertex and triangle counts. Vertices contain three signed 16-bit coordinates in 1/65534 units and three signed 8-bit normal components. Three u16 indices make a triangle. The six final blocks have a u32 vertex count and three bytes per vertex. Four square-root encoded, six-bit weights represent room lights, outside light, the screen and the rear strips, from least to most significant bits. Rebuild after changing geometry, light placement or vertex order.

### Lighting

The OLED windows have separate Lower Manhattan and Midtown sightlines. The 1,055 oriented building envelopes in `../skyline.bin` derive from [Building Footprints](https://data.cityofnewyork.us/d/5zhs-2jue), provided by the New York City Office of Technology and Innovation through NYC Open Data. Sixty foreground buildings have stepped envelopes derived from the [City of New York 3D Model](https://maps.nyc.gov/download/3dmodel/DA_WISE_GML.zip), CityGML delivery area 12. The offline conversion joins neighbouring roof polygons at similar heights, simplifies contours to the viewing distance, and triangulates the caps. The 328 sections in `../rooflines.bin` use half-metre coordinates. These are two composed views. Facades, lighting, reflections, the waterfront and spires are illustrative. There is no city data request during playback.

Each nine-byte record stores two signed little-endian plan coordinates and a roof height in quarter metres, two one-byte spans in metres, and one byte for the footprint angle in 1/256 of a quarter turn. Negative X selects the Lower Manhattan view. Positive X selects Midtown. Outside the Penthouse, the shader uses the browser's local date, offset and a representative point in its time zone to approximate the solar direction and daylight. A clock-only curve is used if the time zone is unknown. Windows turn on in groups at dusk. No location permission is requested.

The Rust integrator traces 16 shadow samples per area source, 32 cosine-weighted first reflections and 16 second reflections per interior vertex. The Den reserves two coefficients for screen visibility through the curved glass and indirect return. Its reference bake traces against the actual 16∶9 cabinet. At playback the six phosphor patches sit 3.1% of the shorter screen dimension inside the glass. The renderer uses Snell refraction, Fresnel reflection and a fitted absorption coefficient. These are optical approximations. As the cabinet turns, its reference shadows give way to the rotated source normals. Blender Cycles integrates the same geometry at the six seats with five diffuse bounces. The RGB channels separate fixtures, exterior and the screen. A ray from the seat addresses the matching chart when looking around. As the camera moves away, shading uses the vertex weights. This avoids moving a baked shadow across a foreground object.

For OLED, the additional 512 × 512 map in slot five is a calibrated approximation based on the solids in `lounge.rs`. The upper and lower halves represent the upper and lower screen rows. RGB separates three columns. Shaders combine those responses with colors sampled on the GPU from the current video. Rear strip lighting uses the nearest screen perimeter. Screen sizes other than the reference are area-scaled. Specular highlights, reflections and the local time daylight curve are approximations.

### Rebuilding

Run from the GPUI app directory with Rust, Blender 4.5 LTS and FFmpeg with WebP support. The pack supplies the existing cabinet materials. Keep temporary geometry, renders and local file metadata out of the release.

```sh
set -eu
scratch=$(mktemp -d)
blender -b --factory-startup --python-exit-code 1 -P src/space/forms.py -- "$scratch/forms.bin"
blender -b --factory-startup --python-exit-code 1 -P src/space/weave.py -- "$scratch"
ffmpeg -loglevel error -i "$scratch/crochet.png" -i "$scratch/cane.png" -filter_complex 'vstack=inputs=2,format=yuv420p' -frames:v 1 -map_metadata -1 -c:v libwebp -quality 89 -compression_level 6 "$scratch/weave.webp"
rustc --edition=2024 -O src/space/bake_sets.rs -o "$scratch/bake-sets"
BLUEFIN_CYCLES="$scratch" "$scratch/bake-sets" "$scratch/forms.bin" > /dev/null
blender -b --factory-startup --python-exit-code 1 -P src/space/irradiance.py -- "$scratch"
ffmpeg -loglevel error -framerate 1 -i "$scratch/light%d.png" -vf 'tile=2x3,format=yuv420p' -frames:v 1 -map_metadata -1 -c:v libwebp -quality 84 -compression_level 6 "$scratch/light.webp"
"$scratch/bake-sets" "$scratch/forms.bin" "$scratch/light.webp" "$scratch/weave.webp" > "$scratch/furnishings.bin"
test "$(wc -c < "$scratch/furnishings.bin")" -le 1048576
cp "$scratch/furnishings.bin" assets/cabinets/furnishings.bin
rustc --edition=2024 --test -O src/space/bake.rs -o "$scratch/check"
"$scratch/check"
cargo test --locked --features render-tests --lib cabinets
```

### Penthouse sky

The clock uses UTC and a fixed viewer at 40.7128° N, 74.0060° W and 60 m above sea level. No location permission, sky feed or remote ephemeris is used. Positions are geometric, without atmospheric refraction. The solver uses [USNO solar coordinates](https://aa.usno.navy.mil/faq/sun_approx) and [sidereal time](https://aa.usno.navy.mil/faq/GAST), [Paul Schlyter’s lunar orbit and perturbations](https://stjarnhimlen.se/comp/ppcomp.html), and observer parallax. The test vectors use Skyfield with JPL DE440s. The appearance of the sky and moonlight is an artistic approximation.

The separate star data file `../bright-stars.bin` is adapted from [David Nash’s HYG Database v4.1](https://github.com/astronexus/HYG-Database) under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The adapted catalogue retains that license. It includes rows with a Hipparcos ID and apparent visual magnitude at most 3.3 in source order. Each six-byte record contains little-endian right ascension (unsigned, 65536 units per turn), signed declination (32767 units per quadrant), magnitude plus 1.5 and signed B−V colour index (both in units of 0.02, with 0.5 as the colour fallback). Coordinates are J2000 with precession applied at display time. The player omits individual proper motions.
