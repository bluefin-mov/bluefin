# Playback cabinets

The walnut portable and brushed metal stereo are original Bluefin renders. The Heritage television adapts [Television 01 by Gabriel Radić](https://polyhaven.com/a/Television_01) from Poly Haven under [CC0](https://polyhaven.com/license). A separate retaining ring surrounds the tube. The front badge carries the full Bluefin name in the dark palette. The rear plate uses a worn TUNR mark and the light Bluefin mark on the left, with the line “Model N. 7/9Mk59”. The renderer preserves the dimensions of the end caps and controls when it extends the rails.

The web client fetches local cabinet assets on demand. A Heritage television uses a WebP with a transparent opening and, when video textures are available, a GPU model. The mesh contains no program footage. The browser supplies the current frame. A stream that does not allow texture access keeps its native decoder surface with the projected glass and bezel. Turning the TV requires the GPU model.

The four original, AI-generated room backdrops are loaded independently of the cabinets. In the interactive rooms each installation belongs to one physical space. The Den, Penthouse, Studio Loft and Listening Room offer a TV seat and a separate music position. The Parlor is for records and radio. The Theater is for projection. Each room has a calibrated furniture surface height. The display, controls, lighting and record sleeve are rendered separately at runtime.

### Parlor and listening positions

The Penthouse amplifier is centred on the wall beneath the moon print. The camera pivot, tap target and physical controls use the same receiver transform. Its record storage is below the amplifier. The Parlor is audio only and its light bake excludes the screen and strip emitters.

The Parlor material atlas replaces the panorama at the existing lazy asset URL. Its top row contains wallcovering, parquet, walnut and carved chair colours. Its lower row contains a wool carpet, two paintings and three independent roughness channels. World-space wall and floor coordinates repeat in metres. Chairs, art and the carpet use authored UV coordinates. The OpenUSD exporter reads the same triangle corner coordinates from each scene's companion UV file.

The carved chairs adapt [Arm Chair 01](https://polyhaven.com/a/ArmChair_01). The surfaces use [Floral Jacquard](https://polyhaven.com/a/floral_jacquard), [Herringbone Parquet](https://polyhaven.com/a/herringbone_parquet) and [Fine Grained Wood](https://polyhaven.com/a/fine_grained_wood) from Poly Haven under CC0. The wallcovering and upholstery were recoloured for the room. The Metropolitan Museum of Art provides the public domain [medallion carpet](https://www.metmuseum.org/art/collection/search/448422), [The Oxbow](https://www.metmuseum.org/art/collection/search/10497) and [The Veteran in a New Field](https://www.metmuseum.org/art/collection/search/11145).

To regenerate the charts use the 1K glTF chair buffer, the 1K JPG diffuse and roughness maps and the Met's primaryImageSmall JPEG files named by object ID. Keep the upstream map filenames. The chair mesh stores quantised positions, split normals, texture coordinates and 16-bit indices.

```sh
python3 src/space/pack_parlor.py "$inputs" "$scratch/parlor"
cp "$scratch/parlor/parlor-chair.bin" src/space/
cp "$scratch/parlor/parlor-360.webp" assets/cabinets/
```

## Mesh format

The first four bytes of heritage.bin spell BFTV. The following little-endian u32 gives the vertex byte count. Each triangle has three 16-byte vertices containing signed 16-bit XYZ coordinates in tenths of a millimeter, a signed 16-bit surface selector, normalized unsigned 16-bit UV coordinates and four signed normalized bytes for the normal and padding. The remaining bytes are a 2048 × 2048 WebP atlas of the cabinet. The mesh and atlas together must fit the packaged clients’ 512 KiB limit.

The tube has a 360 × 270 mm reference aperture. Its UVs project the 162 original glass triangles from a virtual deflection center 130 mm behind the model origin onto a plane 304 mm from that center. The fragment shader uses those UVs for the program and the scanline phase. When original field information is absent, the renderer estimates the line count from the decoded height. The model simulates a stable picture without interlaced flicker.

## Listening rooms

The Parlor globe uses a small binary mask generated with `src/space/globe.py` from [Natural Earth 1:110m land](https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-land/), public domain. The model has a separate paper surface, brass meridian, horizon ring and turned pedestal. The Loft has an illustrative block of neighbouring buildings outside the front window. These do not belong to the surveyed Penthouse skyline.

The Den uses physical room geometry and metre-scale wall, carpet and furniture finishes. The small material atlas in `moon-print.webp` packs the three print faces and swatches of the veneer, carpet, pile, corduroy, curtain and cane from the Den reference. The map coordinates belong to the individual meshes. The panorama stays out of the room and the camera uses a perspective projection. Parlor, Loft, Cinema and OLED use individual material samples from their reference images. Each surface has its own UV chart. The geometry, camera and depth buffer are shared across seated playback, walking and WebXR. WebGPU uses the player's device and queue. WebGL2 uses the same meshes and decoder. The flat player remains available.

The rooms use metre coordinates with Y up. The design reconstructs visible objects and estimates hidden surfaces. Some decorations remain in their material charts. The OLED windows look out onto separate building faces, sides, roofs and water in forced perspective. The river reflects an angular map baked from the exterior geometry. The sky is shaded from each viewing ray. The tabletop uses the original still life as a material reference. Each glass, the flowers, the flame, the liquid surfaces, the tray and the books have their own depth, normals and light response. The speaker battens, cases, cabinet doors, fabric folds, books and glassware occlude one another. The screen is an independent mesh. The Den's crochet and cane take their colour from the reference. Small Cycles renders of modelled stitches and woven strips add fine relief. The visible pattern guides the estimated stitch spacing. The 156 LP sleeves in the Den and 150 in the Loft have separate spines, jackets and edge faces. The speaker drivers have recessed cones, rubber suspension, dust caps and alloy rims with separate reflectance and roughness values.

The auditorium uses a separate square material atlas under the existing `auditorium-360.webp` host resource name. Its four generated swatches cover velvet, stitched mohair, a gilt cornice and inlaid walnut. The mesh supplies their depth. The curtain tracks, lens frustum and moving masks use the decoded aperture. The house dimmer passes through half light as the curtains open, leaving aisle markers lit during playback. The baked screen response and GPU frame samples approximate reflected light. A display-only decoder can supply a diffuse wash via the compositor but cannot supply a sampled lens image.

### Den materials and TV remote

The TUNR has a rigid 4∶3 faceplate. In **View → TV remote**, Original fits the full picture, Zoom to fill crops the longer dimension (or 3% per edge for an already matching 4∶3 picture) and Stretch to fit uses the entire tube. Changing modes updates the beam, the six light emitters and the native decoder projection together. The original Television 01 mesh, normals and diffuse glass island remain fixed as the raster changes. The **Curve** and **Scan lines** controls affect only the beam. The Den uses a directional light probe traced from the glass into the furnished room. The reflection follows the eye ray and the lamp dimmer, including over unlit phosphor. This is a static-room approximation, so moving guests have no reflections. When the browser composites the video separately, the glass is a premultiplied overlay. The stand has a 1 m deep slab and leaves 30 mm behind it.

The **Den** loads two additional textures on demand. The right wall uses the supplied coastal painting with local restoration to the sky. The frame fits the painting at 4∶3. The conifer print hangs above the swivel chair, with the smallest print just inside the corridor. The lounge and dining area share one 10.82 × 6.12 m space. The dimensions are inferred from the panorama. The lamp, four chairs and bookcase share the same floor and light bake as the lounge. The moon landscape sits inside a recessed linen mat with mitred walnut moulding and an inner brass slip. The upholstery atlas contains crochet, shag, loop carpet and corduroy. Each 96 mm crochet tile uses four staggered groups of three double crochets by six courses. Three plies wind around each yarn path. This is an estimated gauge. The folds, raised rug and individual locks curling over its binding use runtime geometry. The renderer filters the baked fibre detail by pixel footprint.

The pendant models amber opalescent glass and an opal dish beneath the filament. The panes diffuse the light and occlude the view through the shade, so both backends use the same depth pass as the room. The diffuse transmission coefficients for the panes and dish are estimated at 0.49 and 0.79. The receiver shader intersects the direction from the bulb with the conical bands and filters the resulting colour by baked visibility. This approximates the colour of direct light. Indirect light uses scalar transport coefficients.

The chair throw is one continuous rectangular cloth. An offline solver settles it over the seat, arms and back. The browser interpolates the stored folds with the crochet coordinates attached to the original cloth.

The Den evaluates each curved surface again between the lighting probes when it loads. Chairs, lamps, foliage, knitted throws and upholstery use finer steps than the bake. The bottom 640 rows of the Den material sheet store irradiance and contact shadows for eight room planes. The lighting bake traces the TV cabinet in its neutral pose. The picture, bulb levels and daylight update separately.

A planar reflection uses the hall mirror's physical opening and the reflected eye position. The reflected draw reuses the room’s vertex buffer at the original sampling density. It runs only while the mirror intersects the view. Both rendering backends use 32-bit indices in the Den. The other rooms keep their 16-bit draws.

### Optional pack

The four-byte header is BFK9. All sizes, counts and indices are little-endian. Six WebP images follow, each prefixed by its u32 byte count. In order these are the flat auditorium, Bluefin labels, [Dark Wood](https://polyhaven.com/a/dark_wood) maps from Poly Haven under [CC0](https://polyhaven.com/license), cabinet artwork, the six Cycles views and a 384 × 384 cane swatch.

The next u32 gives the byte size of the Blender library. Each template has u16 vertex and triangle counts. Vertices contain three signed 16-bit coordinates in 1/65534 units and three signed 8-bit normal components. The peony template also stores two bytes of petal pigment per vertex. Three u16 indices make a triangle. Each of the six final blocks starts with a u32 compressed byte count. The zlib payload contains five byte planes of length N, a 64 × 10 byte dictionary and N one-byte indices. N is the number of vertices in the selected interior. The planes hold room, sky, screen, rear strip and candle light transport. The independent candle plane uses the upper six bits and is zero outside the Penthouse. A byte encodes 255 times the square root of E / (1 + E). The first six dictionary bytes give the fractional contribution from each patch in picture order and the seventh gives the fraction arriving directly. The final three bytes encode RGB reflectance relative to the scalar transport, with 96 representing unity. Diffuse paths multiply the estimated reflectances of the materials they encounter. A direct ray has unit transfer. The stored colours approximate broad wavelength bands and share a dictionary with the direction weights. The Den uses the third plane for visibility, the fourth for indirect return and the dictionary for the latter. The decoder bounds inflation by the mesh size and checks each index. Rebuild after changing geometry, light placement or vertex order.

The Penthouse uses an adaptation of the [Glass Candle Jar](https://mint.gg/free-3d-models/glass-candle-jar) by Mint, [CC0](https://creativecommons.org/publicdomain/zero/1.0/). Blender checks its source hash, removes the lid and simplifies the jar. The other tabletop models are original. Three flowers use a procedural corolla with six whorls of 68 petals in total. Three smaller heads have independent folded petals and sepals. The reference in `reference/still-life.webp` guides the arrangement and colours. It is excluded from the web build.

Each room's reflection map also holds diffuse visibility in alpha. Cycles traces a short hemisphere against the stationary mesh at floor level (including the theater treads), the front wall and the rear wall. The 410, 205 and 205 rows store the three surfaces in metres using the bounds in `visibility.py` and the corresponding shader. Only diffuse receivers use this term. The movable TV, visitors, flame and mirrored copies cannot cast permanent imprints. Repack after rebuilding the RGB probes. The packer verifies the original RGB values byte for byte.

The optional `still-life.webp` stores the Penthouse optical response at the sofa and listening seat. Each half of the 1952 × 2048 atlas contains four passes (fixtures, windows, screen, candle) at 976 × 306 or 976 × 512. Cycles traces the exported player meshes, crystal cuts, liquid interfaces, brass lattice and wax. RGB stores log₂(1 + 128 × radiance) / 12. The first alpha layer stores camera depth at 143 units per metre. The player projects a visible 3D point into its seat's layers, rejects occluded points, and combines the responses using live light levels and colours. The moving flame, disocclusions and views away from either eye position retain the interactive shader. This approximates refraction between seats and does not trace individual video pixels through the glass at playback time.

The virtual jar starts fresh on the first Penthouse view of a playback session. A 30 mm pool radius, 26 mm of usable wax, assumed density of 900 kg/m³ and a 44 W wick give about 18.3 hours of continuous burn using the [NIST effective heat of combustion](https://tsapps.nist.gov/publication/get_pdf.cfm?pub_id=101159) of 43.8 MJ/kg. The wick and luminous mesh descend with the pool. Smooth air disturbances bend and stretch the flame while a three-band approximation of incandescent emission adjusts its colour. The bake sets the visible brightness separately from the fuel’s total thermal output. The flame and the reflected light share one monotonic clock independent of video playback. Reduced motion keeps the flame steady. This is a reduced model of a particular votive. It does not solve reacting fluid flow or retrace the room on every frame.

### Lighting

The Penthouse is a virtual viewpoint above Upper New York Bay. Both windows use a single local azimuthal equidistant projection with the primary window facing 36.5° true. The 673 distinct oriented building envelopes in `../skyline.bin` derive from [Building Footprints](https://data.cityofnewyork.us/d/5zhs-2jue), provided by the New York City Office of Technology and Innovation through NYC Open Data. 369 foreground buildings have stepped envelopes derived from the [City of New York 3D Model](https://maps.nyc.gov/download/3dmodel/DA_WISE_GML.zip), CityGML delivery area 12. The offline conversion joins neighbouring roof polygons at similar heights, simplifies contours to the viewing distance, and triangulates the caps. Another 105 buildings follow the surveyed footprint at a single roof height. The 1,459 sections in `../rooflines.bin` use half-metre coordinates. The embankments in `../shoreline.bin` follow the [NYC shoreline](https://data.cityofnewyork.us/d/59xk-wagz). Each run is a little-endian u16 vertex count followed by signed 16-bit pairs in quarter metres. Building coverage is limited to selected sightlines. Materials, spires and light schedules are approximations. There is no city data request during playback.

Each ten-byte skyline record stores two signed little-endian 16-bit ground coordinates and a roof height in quarter metres, two spans in metres, a bearing in 1/256 of a quarter turn and a material profile. The roof section indices refer to the compacted records. Profiles 1–6 identify One, Three, Four and Seven World Trade Center, 50 West and 125 Greenwich. Profiles 7–11 cover the four Brookfield Place crowns and 200 West. Profiles 12–17 identify 40 Wall, 70 Pine, 20 Exchange Place, 1 New York Plaza, 55 Water and 8 Spruce. The remaining profiles describe local construction types. The seed for each floor plan follows the footprint when records move.

The adjoining 18-byte records in `../facades.bin` encode a finish, floor pitch and the height and distance of an obstruction in each of eight directions. Floor counts, building age and land use come from [NYC Planning PLUTO](https://data.cityofnewyork.us/d/64uk-42ks) where a lot and plausible building height agree. Other buildings use estimates by construction type. The renderer derives sky visibility and the obstructed solar elevation at each vertex. It interpolates the two directions bracketing the sun to move the shade up or down the wall.

The browser fetches `bay.bin` with the windowed room assets. It contains a zlib stream with an NYH1 header followed by the harbour, statue, rooflines, façades and obstruction lights, each preceded by its little-endian u32 byte count. The portable build embeds these same five data sets. Both use 32-bit indices for the combined city and room. Only indoor surfaces consume indoor lighting records.

[One World Trade Center](https://www.som.com/projects/one-world-trade-center/) has a faceted curtain wall, separate mechanical bands, a communications ring and a mast. The colour choices represent ordinary evenings. [Programmable lighting](https://www.spireworks.org/about/), individual office occupancy and construction changes have no live data feed here. The light schedule uses solar altitude and present-day New York civil time. The warm and cool returns in the harbour use an offline reflection map of the same geometry.

The statue geometry in `../liberty.bin` is adapted from [Statue of Liberty 3D Scan by gomeasure3d](https://doi.org/10.5281/zenodo.10307962), via Objaverse and Sketchfab, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The mesh was decimated, aligned, rescaled and recoloured for the view across the harbour. Its orientation and height follow the [National Park Service description](https://www.nps.gov/stli/planyourvisit/frequently-asked-questions-statue-of-liberty.htm). The other five sections model Fort Wood, the island, the apron and the two parts of each tree. Tree positions are illustrative and constrained by the mapped shoreline and bastions. Each section begins with two little-endian u16 counts for vertices and triangles. Vertices hold three signed i16 centimetre coordinates and three signed normal bytes. Indices are u16.

The harbour includes 82 additional New Jersey structures. The [FAA Digital Obstacle File](https://www.faa.gov/air_traffic/flight_info/aeronav/digital_products/dof/) provides positions and elevations for these and for the more distant towers. The waterfront also uses [2025 Census TIGER/Line area water](https://www2.census.gov/geo/tiger/TIGER2025/AREAWATER/). Building widths, bridge spans, approaches and cable profiles are approximations. The Brooklyn, Manhattan, Williamsburg and Verrazzano-Narrows bridges use pairs of surveyed tower locations. The Bayonne arch is centred on the published obstacle position. Visibility depends on the terrain, intervening buildings and window geometry.

The 192 eight-byte records in `../obstacles.bin` match FAA obstruction records to modeled upper corners and masts. Each stores X and Z offsets in the local window frame in metres, elevation in decimetres, a lighting class and a stable phase. The position is adjusted to the closest suitable rendered surface. Classes follow the file codes R, D, H, M, S, F and W in that order. The current set uses R, D, H and S. Intensity and timing are representative of [FAA obstruction lights](https://www.faa.gov/documentLibrary/media/Advisory_Circular/150-5345-43J.pdf). The signal at the eye uses inverse-square attenuation and an atmospheric extinction estimate. The actual fixture type, flash phase and measured luminance at a particular site are unknown. Window and skyline returns in the river use a filtered approximation.

Nine vessels follow separate lanes on both sides of the viewpoint. A tenth, a product tanker in [Upper Bay anchorage 20-D](https://www.law.cornell.edu/cfr/text/33/110.155), moves slightly at anchor with [white anchor lights and deck illumination](https://www.law.cornell.edu/cfr/text/33/83.30). Reference proportions include the [26 m passenger catamaran](https://www.incatcrowther.com/ships/ferries/commuter/ic16019/) and the [Staten Island Ferry](https://www.nyc.gov/html/dot/html/ferrybus/ferry-facts.shtml). Navigation lights use vessel-relative sectors and nominal intensities from the [US Coast Guard navigation rules](https://www.navcen.uscg.gov/navigation-rules-amalgamated). The hulls, lights, Kelvin wakes and reflected lights use one simulation clock. These are illustrative passages, independent of vessel tracking services.

The coastline preserves projecting piers at the edges of both window views. Triangles for elevated ground are constrained to land to keep hills from spanning bends in the river. Liberty Island has its own shoreline and is excluded from the general terrain. The terrain uses USGS elevation data via [Mapzen Terrain Tiles](https://github.com/tilezen/joerd/blob/master/docs/attribution.md). The indexed mesh in `../harbor.bin` uses seven-byte vertices with whole metres for the ground plane, decimetres for elevation and one material byte. A little-endian u16 vertex count precedes the vertices and u16 triangles follow. The distant mesh includes terrain, bridge structures, 229 silhouettes from the obstacle survey and 298 additional oriented building envelopes selected from NYC Building Footprints for their visible height above nearer roofs. The code omits roof caps and back faces hidden from the entire room.

The port beyond Liberty Island uses samples from the [USGS 3DEP](https://www.usgs.gov/3d-elevation-program/what-3dep) NJ_NE6County_B23 point cloud, tiles K7A16, K7B13, K7B9 and K7C4. The offline reduction transforms New Jersey State Plane horizontal coordinates and NAVD88 elevations in US survey feet into the same local metre grid as the city. It groups returns by bearing and depth, rejecting sparse outliers and obscured surfaces. The result has 283 groups of visible structures. These are simplified massing models. Gaps in survey coverage, moving equipment, facade details, tides and changes since the survey limit accuracy. The model is for visualisation only.

The first three rows of `waterfront.webp` contain colour, emission and roughness for eight [ambientCG](https://ambientcg.com/a/Facade022B) facade materials, released under [CC0](https://docs.ambientcg.com/license/). The source tiles use Facade011, 014, 018A, 021A, 022A, 023A, 024A and 025A in order, with the corresponding B variants for emission where available. The last row is the 2048 × 256 PPM emitted by the lighting baker with `--river`. Its channels encode daylight response, night illumination and inverse distance. Each half projects one bank from water level. Area-filter the four stacked rows to 1024 × 512, 512 × 256 and 256 × 128 pixels. Pack the two smaller levels vertically to the right of the largest level. Moving normals sample the map at the reflected angle.

[Tribute in Light](https://www.911memorial.org/visit/memorial/tribute-light) appears from the evening of September 11 through dawn in New York. The two arrays are positioned approximately about the centre of the Battery Parking Garage roof, south of the memorial. Depth testing hides the lower columns behind intervening buildings.

Negative X points toward Lower Manhattan and positive X toward Liberty Island. Outside the Penthouse, the shader uses the browser's local date, offset and a representative point in its time zone to approximate the solar direction and daylight. A clock-only curve is used if the time zone is unknown. Windows turn on in groups at dusk. No location permission is requested.

The portable CPU integrator traces 48 shadow samples on the picture and 16 per other area source, 32 cosine-weighted first reflections and 16 second reflections per interior vertex. The Den reserves two coefficients for screen visibility through the curved glass and indirect return. Its reference bake traces against the actual fixed 4∶3 receiver. At playback the six phosphor patches sit 3.1% of the shorter screen dimension inside the glass. The renderer uses Snell refraction, Fresnel reflection and a fitted absorption coefficient. These are optical approximations. As the cabinet turns, its reference shadows give way to the rotated source normals. Blender Cycles integrates the same geometry at the six seats with five diffuse bounces. The fixture and sky channels supplement the vertex lighting near the reference view.

The GPU area-averages every displayed source pixel into a 96 × 64 radiance map in linear light. It splits pixels across cell boundaries by covered area and uses zero energy outside the picture. Rough reflections filter this map. Diffuse transport uses a second reduction to six 32 × 32 regions. At each vertex the decoder combines those six radiances with the local transport weights before interpolation. In the Theater each traced path includes the throw from the lens, fabric incidence, lens falloff and a diffuse screen reflectance of 0.86. The active aperture, shutter and curtain cue scale the return. The flat panel rear strips use a separate perimeter sample. Gloss uses the reflected eye ray and a filtered intersection with the finite picture. The Penthouse table uses contact occluders and dielectric reflection. The glassware uses an approximate second interface and absorption through a cylindrical volume. These are approximations for fixed furniture and reference display sizes. No frame data leaves the GPU for the lighting pass. When pixel sampling is unavailable the native compositor fallback has limited colour response.

### Baking room lighting on Apple silicon

The checked-in lighting was baked with Metal. Run these commands from the GPUI app directory on a Mac with hardware ray tracing, Xcode command line tools, Python 3 and Rust. This keeps the existing shapes and texture atlases. For new geometry, first run the full rebuild below, then recompile the Rust example to embed the new pack.

```sh
set -eu
scratch=$(mktemp -d)
cargo build --locked --release --example bake-sets --target-dir "$scratch/target"
xcrun clang++ -std=c++17 -O3 -fobjc-arc -framework Foundation -framework Metal src/space/metal/bake.mm -o "$scratch/bake"
cp src/space/metal/transport.metal "$scratch/"
"$scratch/bake" --check
python3 tests/metal-transport.py "$scratch/bake"
BLUEFIN_METAL_BAKER="$scratch/bake" "$scratch/target/release/examples/bake-sets" > "$scratch/uncompressed.bin"
python3.12 -m venv "$scratch/usd"
"$scratch/usd/bin/python" -m pip install zopfli
"$scratch/usd/bin/python" src/space/metal/compact.py "$scratch/uncompressed.bin" "$scratch/furnishings.bin"
test -s "$scratch/furnishings.bin"
test "$(wc -c < "$scratch/furnishings.bin")" -le 1048576
cp "$scratch/furnishings.bin" assets/cabinets/furnishings.bin
cargo test --locked --features render-tests --lib light_profiles
```

The Rust packer supplies the room triangles, receiver normals, material response, Den cabinet and area lights. The helper compiles the adjacent Metal kernel at runtime. It takes 64 direct samples per area light and per screen region, then traces 1,024 cosine-weighted paths per interior receiver through up to ten diffuse reflections. Paths terminate early when all throughput components fall below 0.00001 of their starting values. The first reflection samples each of the six screen regions independently. The analytic checks cover a square emitter, obstruction, transmission, coloured reflection and directionality. Leave `BLUEFIN_METAL_BAKER` unset for the portable CPU bake. A requested Metal bake fails if the helper cannot run.

The player recombines the precomputed weights with live video and fixture levels. Visibility uses the reference geometry. Reflectance is approximated in RGB, thin surfaces use a transmission coefficient and sources use softened falloff at short distances. The diffuse bake does not resolve caustics or trace each video pixel at playback. The helper is only needed when rebuilding the asset.

The Den uses separate short loop and long cut pile surfaces. Their estimated linear diffuse reflectances are 0.16 and 0.098. The darker pile has inter-fibre occlusion, with a broad grazing response instead of a varnish-like highlight. The [Carpet Institute’s measured examples](https://www.carpetinstitute.com.au/wp-content/uploads/Carpets274_Light-Reflectance.pdf) illustrate how strongly the dye and construction affect reflectance. [Microfibre sheen](https://docs.omniverse.nvidia.com/materials-and-rendering/latest/templates/parameters/OmniSurface_Sheen.html) informs the edge response. [Walnut measurements](https://www.spectraldb.com/measurements/00440/) inform the panelling. Other finish values are estimates using [Epic’s material conventions](https://dev.epicgames.com/documentation/en-us/unreal-engine/physically-based-materials-in-unreal-engine) and [dielectric interface optics](https://www.pbr-book.org/3ed-2018/Reflection_Models/Specular_Reflection_and_Transmission). A photographed swatch alone cannot determine the full angular scattering function.

The final packing pass zlib-compresses the shared 77,037-byte Blender library with a ZFR1 tag, recompresses the six transport arrays and checks that every decoded byte matches. For a local edit, set BLUEFIN_REBAKE_ROOMS to a comma-separated list of changed room indices. Omit it for changes to shared geometry or transport. Refresh the matching fixture paths and device traces after geometry changes.

### Independent fixtures and OpenUSD

Rebuild the companion pack with the same receiver ordering as the lighting bake above. The point-to-light contributions are clustered into 96 profiles per room. Brightness, white temperature and RGB adjust the individual lights under the main dimmer. Candle, daylight, picture and backlight have separate paths. The player uses the original main dimmer if the companion pack is unavailable.

```sh
mkdir -p "$scratch/scenes"
BLUEFIN_LIGHT_SCENES="$scratch/scenes" "$scratch/target/release/examples/bake-sets"
"$scratch/usd/bin/python" -m pip install numpy usd-core==26.11
# Optional convergence check. Each result bins reflection pairs from 1–2 through 15–16.
"$scratch/usd/bin/python" tests/metal-bounces.py "$scratch/bake" "$scratch/scenes" > "$scratch/bounces.json"
for id in 0 1 2 3 4 5; do
  "$scratch/bake" --fixtures < "$scratch/scenes/$id.bfm" > "$scratch/scenes/$id.raw"
done
"$scratch/usd/bin/python" src/space/metal/fixtures.py "$scratch/scenes" "$scratch/scenes" "$scratch/fixtures.bin"
BLUEFIN_DEVICES="$scratch/scenes/devices" cargo test --locked --manifest-path apple-room/Cargo.toml export_room_devices -- --ignored
"$scratch/usd/bin/python" src/space/metal/stereo.py "$scratch/scenes" "$scratch/bake"
"$scratch/usd/bin/python" src/space/metal/stereo.py "$scratch/scenes" "$scratch/fixtures.bin" assets/cabinets/fixtures.bin
```

The BFL2 companion adds six length-prefixed fields after the BFL1 records. Each nonempty field inflates to a 256-entry table and one index per fixed audio vertex. Entries contain five square-root encoded gains for house, sky, screen, edge lighting and candle, plus the lamp profile. The M4 traces 1,024 paths per distinct position and normal with up to ten diffuse bounces. Album covers and moving controls have no baked occlusion. The TV contribution uses a fixed display pose and approximate colour sampling in the live renderer. The equipment shadows in the surrounding room remain approximations.

For editable lighting studies, export the harbour and installed equipment, then convert the BFM files. The stage generator can also run with just the BFM files for a minimal transport diagnostic.

```sh
sh src/space/metal/charts.sh "$scratch/scenes"
BLUEFIN_WATERFRONT="$scratch/scenes/Waterfront.bin" "$scratch/target/release/examples/bake-sets"
BLUEFIN_DEVICES="$scratch/scenes/devices" cargo test --locked --manifest-path apple-room/Cargo.toml export_room_devices -- --ignored
for name in Atlas Hardware Heritage; do
  ffmpeg -v error -i "$scratch/scenes/devices/$name.webp" -frames:v 1 "$scratch/scenes/$name.png"
done
"$scratch/usd/bin/python" src/space/metal/rooms.py "$scratch/scenes"
```

Keep the PNG textures and the Textures directory beside the USDC files. The converter reopens each metre-scale Y-up stage and checks mesh and light counts. Use the Seat camera. The installation on /Room/Device includes both listening and viewing equipment where the room has both. Each source retains its spans and relative power in the `bluefin:emitter` attribute. Den includes an instanced pile and the TUNR faceplate with separate phosphor UVs. Penthouse includes a static, metre-scale harbour. The Theater rectangle represents the lit projection surface. The stages use preview finishes and approximate opacity. Shader-driven display pixels, animation and view-dependent effects remain in the player. Keep the editor and its working scenes outside the public app package.

### Rebuilding

Run from the GPUI app directory with Rust, Blender 4.5 LTS and FFmpeg with WebP support. The atlas packer uses Python with NumPy and Pillow. Set CANDLE_GLB to the original Mint jar download and TV_DIFFUSE to the original Television_01_diff_2k.jpg from Poly Haven. The pack supplies the existing cabinet materials. Keep temporary geometry, renders and local file metadata out of the release.

```sh
set -eu
scratch=$(mktemp -d)
blender -b --factory-startup --python-exit-code 1 -P src/space/forms.py -- "$scratch/forms.bin" "$CANDLE_GLB"
blender -b --factory-startup --python-exit-code 1 -P src/space/weave.py -- "$scratch"
ffmpeg -loglevel error -i "$scratch/cane.png" -vf format=yuv420p -frames:v 1 -map_metadata -1 -c:v libwebp -quality 89 -compression_level 6 "$scratch/weave.webp"
blender -b --factory-startup --python-exit-code 1 -P src/space/textiles.py -- "$scratch"
ffmpeg -loglevel error -i "$scratch/afghan.png" -i "$scratch/shag.png" -i "$scratch/loop.png" -i "$scratch/rib.png" -filter_complex 'xstack=inputs=4:layout=0_0|512_0|0_512|512_512,format=yuv420p' -frames:v 1 -map_metadata -1 -c:v libwebp -quality 85 -compression_level 6 assets/cabinets/textiles.webp
rustc --edition 2024 -O src/space/bake_throw.rs -o "$scratch/bake-throw"
"$scratch/bake-throw" > "$scratch/throw.bin"
cp "$scratch/throw.bin" assets/cabinets/throw.bin
cargo build --locked --release --example bake-sets --target-dir "$scratch/target"
cp "$scratch/target/release/examples/bake-sets" "$scratch/bake-sets"
"$scratch/bake-sets" --den-shadows > "$scratch/den.pgm"
"$scratch/bake-sets" --den-glass > "$scratch/probe.pgm"
sh src/space/den-materials.sh "$scratch/den.pgm" "$scratch/probe.pgm" "$TV_DIFFUSE"
BLUEFIN_TABLE="$scratch/seat.mesh" "$scratch/bake-sets" "$scratch/forms.bin"
for pass in room:40 screen:28 fire:32 burn:64; do
    blender -b --factory-startup --python-exit-code 1 -P src/space/table.py -- "$scratch" "${pass%:*}" "${pass#*:}"
done
# Optional reference and oblique camera checks
for view in proof turn; do
    blender -b --factory-startup --python-exit-code 1 -P src/space/table.py -- "$scratch" "$view" 72
done
BLUEFIN_CYCLES="$scratch" "$scratch/bake-sets" "$scratch/forms.bin" > /dev/null
mkdir -p "$scratch/contact"
BLUEFIN_VISIBILITY="$scratch/contact" cargo test --locked --features render-tests --lib export_architecture -- --ignored
blender -b --factory-startup --python-exit-code 1 -P src/space/metal/visibility.py -- "$scratch/contact"
python3 src/space/metal/pack_visibility.py "$scratch/contact" assets/cabinets
# Use a clean directory for the two-seat bake. SURFACE9 holds the UE light passes.
mkdir -p "$scratch/optics"
BLUEFIN_TABLE_MESH="$scratch/optics/table.mesh" cargo test --locked --features render-tests --lib export_table_optics -- --ignored
blender -b --factory-startup --python-exit-code 1 -P src/space/metal/optics.py -- "$scratch/optics" both 84 "$SURFACE9"
python3 src/space/table_atlas.py "$scratch/optics" assets/cabinets/still-life.webp
blender -b --factory-startup --python-exit-code 1 -P src/space/irradiance.py -- "$scratch"
ffmpeg -loglevel error -framerate 1 -i "$scratch/light%d.png" -vf 'tile=2x3,format=yuv420p' -frames:v 1 -map_metadata -1 -c:v libwebp -quality 84 -compression_level 6 "$scratch/light.webp"
"$scratch/bake-sets" "$scratch/forms.bin" "$scratch/light.webp" "$scratch/weave.webp" > "$scratch/furnishings.bin"
test "$(wc -c < "$scratch/furnishings.bin")" -le 1048576
cp "$scratch/furnishings.bin" assets/cabinets/furnishings.bin
rustc --edition=2024 --test -O src/space/bake.rs -o "$scratch/check"
"$scratch/check"
cargo test --locked --features render-tests --lib cabinets
```

The [Tribute in Light](https://www.911memorial.org/visit/memorial/tribute-light) beams use the Battery Parking Garage footprint. The two 48-foot squares are centred symmetrically about the roof centroid. Their separation is estimated to keep both arrays inside the roof outline. The effect is active from dusk on September 11 to dawn on September 12 in New York.

### Penthouse sky

The player takes the current UTC instant from the device clock. It uses a fixed WGS84 observer at 40.69430° N, 74.03710° W, 60 m above sea level, with the same 36.5° bearing as the waterfront. Changing the device time zone or crossing a daylight saving boundary preserves the sky at a given instant. The calculation runs locally at most once per displayed second and refreshes after a suspended tab resumes.

The Rust solver uses [sidereal time](https://aa.usno.navy.mil/faq/GAST), solar and lunar periodic terms (Meeus, *Astronomical Algorithms*, chapters 25 and 47), precession, leading nutation terms and topocentric parallax. It approximates UT1 with UTC and assumes modern TT−UTC of 69.184 s. The Moon’s illuminated fraction and terminator use the Sun–Moon–observer geometry before atmospheric bending. Angular sizes follow distance. The overlap of apparent discs attenuates sunlight during a solar eclipse. A projected Earth shadow attenuates lunar light during a lunar eclipse.

The physical radii are [695,700 km for the Sun](https://nssdc.gsfc.nasa.gov/planetary/factsheet/sunfact.html) and [1,737.4 km for the Moon](https://nssdc.gsfc.nasa.gov/planetary/factsheet/moonfact.html). Earth uses a 6,378.137 km equatorial radius and inverse flattening of 298.257223563. The apparent radius is the arcsine of the radius divided by the observer distance. The photosphere uses linear limb darkening. The renderer intersects viewing rays with the lunar sphere, perturbs its surface with terrain heights and applies the [IAU lunar orientation](https://naif.jpl.nasa.gov/pub/naif/generic_kernels/pck/pck00011.tpc) at signal emission time.

All visible lunar light comes from reflected sunlight. The solver combines geometric albedos of 0.12 for the Moon and 0.434 for Earth, inverse-square dilution, the [empirical lunar phase law](https://articles.adsabs.harvard.edu/pdf/1991PASP..103.1033K) and a Lommel–Seeliger surface response. The first Earth reflection uses a Lambert phase function. Repeated Earth–Moon reflections form a rapidly converging geometric series. At mean distance a full Moon delivers about one part in 408,000 of unattenuated sunlight at one AU. Surface brightness and total irradiance have different units. The display compresses brightness after extinction and adapts exposure at night. Earthshine uses a global mean Earth, with no city-by-city upward emission model.

The 21,760-byte `lunar.bin` data pyramid comes from the [NASA CGI Moon Kit](https://science.nasa.gov/svs/cgi-moon-kit/) by NASA/GSFC, Arizona State University and MIT. LROC WAC supplies relative contrast, LOLA supplies elevation. The displayed disc typically spans just a few pixels. Four grids from 128 × 64 to 16 × 8 share unused space in the waterfront texture. A missing grid leaves a neutral sphere. To regenerate, download [WAC colour](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720/lroc_color_2k.jpg) and [LOLA heights](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720/ldem_4_uint.tif) into a scratch directory and run these commands from the app directory.

```sh
ffmpeg -loglevel error -i "$scratch/lroc_color_2k.jpg" -f rawvideo -pix_fmt rgb24 "$scratch/albedo.u8"
ffmpeg -loglevel error -i "$scratch/ldem_4_uint.tif" -f rawvideo -pix_fmt gray16le "$scratch/height.u16"
rustc --edition 2024 -O examples/lunar-grid.rs -o "$scratch/lunar-grid"
"$scratch/lunar-grid" "$scratch/albedo.u8" "$scratch/height.u16" > assets/cabinets/lunar.bin
```

The clear-air model assumes 10 °C and approximately 1003 mbar. It uses Saemundsson refraction near the horizon, [Kasten–Young optical air mass](https://doi.org/10.1364/AO.28.004735), RGB extinction, Rayleigh and forward aerosol scattering. The sky, wave highlights and window illumination share the incident directions. Surveyed roof extents approximate direct shadowing. The shader traces direct and water-reflected directions through the two window banks. The reflected path uses a virtual eye below the surface, dielectric Fresnel reflectance at index 1.333 and unresolved wave slopes for a light breeze. It approximates scattering, surface roughness, urban haze and dark adaptation. Clouds are procedural. The model has no live weather or location dependency.

Run `cargo test --locked --features render-tests --lib sky::tests` to check the positions and phases against independent [JPL DE440s](https://ssd.jpl.nasa.gov/planets/eph_export.html) fixtures evaluated with [Skyfield](https://rhodesmill.org/skyfield/positions.html), as well as clock transitions, eclipses and skyline occlusion.

The separate star data file `../bright-stars.bin` is adapted from [David Nash’s HYG Database v4.1](https://github.com/astronexus/HYG-Database) under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The adapted catalogue retains that license. It includes rows with a Hipparcos ID and apparent visual magnitude at most 3.3 in source order. Each ten-byte record contains little-endian right ascension (unsigned, 65536 units per turn), signed declination (32767 units per quadrant), magnitude plus 1.5 and signed B−V colour index (both in units of 0.02, with 0.5 as the colour fallback). The last four bytes store the two signed little-endian proper motions (μα cos δ, μδ) in milliarcseconds per year. The vertex shader advances the J2000 coordinates using those motions before applying the observer basis and atmospheric refraction. The catalogue contains 233 bright stars.

### Receiver geometry

The monitor loudspeakers and turntable in the room kit are adapted from
[Vintage Stereo Hi-Fi Stack w/ Speakers](https://sketchfab.com/3d-models/vintage-stereo-hi-fi-stack-w-speakers-31f5862ac47b436f8db70f8aa47d2b07)
by [Glowbox 3D](https://sketchfab.com/ra3id), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The components were separated, rescaled, quantized and given a shared albedo
chart with Bluefin's meter and tuner scales. The receiver chassis, controls,
lighting and display cases are built in Rust. For a rebuild with NumPy,
Pillow and Adwaita Sans installed, use the original
[GLB](https://huggingface.co/datasets/allenai/objaverse/resolve/main/glbs/000-136/31f5862ac47b436f8db70f8aa47d2b07.glb)
and run `python3 src/space/pack_hifi.py stereo.glb assets/cabinets/furnishings.bin updated.bin assets/cabinets/bluefin-badge.webp` with resvg on PATH. The packer reads the two Bluefin Connect SVGs and the bundled Inter Bold typeface. It removes the background from the mark and uses the fin colour for the wordmark. The waves retain the source periwinkle on both finishes. The tuner keeps its original UV atlas from `heritage.bin`.
